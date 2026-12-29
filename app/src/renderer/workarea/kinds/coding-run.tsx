// A coding tool at work, in the terminal that Goober started it in. It is called
// what the user calls it, or what it says that it works on, or by the tool's name.
// One that is over is called what it said last. What it does and whether it is
// over is the engine's to say, and so is whether it waits: see data/marks.ts.

import type { CodingRun, CodingRunState, TabKind } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { atWords } from "../../home/when.ts";
import { hasCode } from "../../nav/data/problems.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import { Button, Problem, useAction } from "../../settings/parts/parts.tsx";
import { TOOL_NAMES } from "../../settings/tools.tsx";
import { call } from "../../shell/engine.ts";
import * as terminals from "../../terminal/data.ts";
import { TerminalPane } from "../../terminal/pane.tsx";
import { canPark } from "../../tools/names.ts";
import { areaOf } from "../data/areas.ts";
import {
  areRunsKnown,
  goesOn,
  learnRun,
  readRuns,
  watchRuns,
} from "../data/runs.ts";
import { useSeen } from "../data/seen.ts";
import { useWayToAsked, WHAT_IT_WAS_ASKED } from "../plan/asked.ts";
import {
  type ClosingProps,
  type Doubt,
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";
import { givenName, ownName } from "./names.ts";
import { filesFor } from "./printed-files.ts";
import { goOnWith } from "./start-run.ts";

const KIND: TabKind = "coding_run";

const AT_WORK: ReadonlySet<CodingRunState> = new Set([
  "starting",
  "working",
  "working_background",
]);

/** Nothing is lost when one of these is closed, if its conversation is known. */
const AT_REST: ReadonlySet<CodingRunState> = new Set([
  "idle",
  "done",
  "errored",
]);

const terminalOf = (run: string | null): string | null =>
  readRuns().get(run ?? "")?.terminal_id ?? null;

export const nameOfTool = (tool: string): string =>
  (TOOL_NAMES as Record<string, string>)[tool] ?? "Coding agent";

type Named = Pick<CodingRun, "tool" | "terminal_id" | "state" | "last_title">;

/** What the user knows it by. */
export function nameOfRun(run: Named): Pick<TabFacts, "name" | "given"> {
  const terminal = terminals.all().get(run.terminal_id ?? "");
  const own = ownName(terminal?.name);
  if (own !== undefined) return { name: own };
  const tool = nameOfTool(run.tool);
  // Many say only what they are called at the end, and one that goes on works on
  // something that it has not said yet.
  const last = goesOn(run) ? undefined : givenName(run.last_title, tool);
  return (
    givenName(terminal?.screen?.title, tool) ??
    (last?.given && { ...last, given: { ...last.given, last: true } }) ?? {
      name: tool,
    }
  );
}

/** Undefined while it is only called by the name of the tool. */
export function titleOfRun(run: Named): string | undefined {
  const { name } = nameOfRun(run);
  return name === nameOfTool(run.tool) ? undefined : name;
}

const watchBoth = (changed: () => void): (() => void) => {
  const stops = [watchRuns(changed), terminals.watch(changed)];
  return () => {
    for (const stop of stops) stop();
  };
};

/**
 * The same of a run that a sentence of Goober's is about. What the tool said is in
 * quotes there, so that nobody takes it for a part of that sentence.
 */
export function useTitleOfRun(id: string | null): string | undefined {
  const read = () => {
    const run = readRuns().get(id ?? "");
    const title = run && titleOfRun(run);
    return title && nameOfRun(run).given ? `\u201c${title}\u201d` : title;
  };
  return useSyncExternalStore(watchBoth, read, read);
}

function facts(id: string | null): TabFacts {
  const run = readRuns().get(id ?? "");
  const name = run ? nameOfRun(run) : { name: nameOfTool("") };
  if (run === undefined && !areRunsKnown())
    return { ...name, closes: "not_now" };
  return run !== undefined && goesOn(run)
    ? { ...name, works: AT_WORK.has(run.state), closes: "asks" }
    : { ...name, over: true, closes: "at_once" };
}

/**
 * For one that has ended and has no screen any more, as after a restart. What
 * matters then is that nothing is lost.
 */
export function goneOf(
  run: Pick<CodingRun, "tool" | "state" | "changed_at" | "can_resume">,
  now: number,
): string {
  const tool = nameOfTool(run.tool);
  const ended =
    // Nobody saw when that was.
    run.state === "lost"
      ? `${tool} ended when Goober's engine stopped`
      : `${tool} ended ${atWords(run.changed_at, now)}`;
  return run.can_resume
    ? `${ended}. Its screen is gone, but the conversation is still there.`
    : `${ended}, and its screen is gone.`;
}

/** For one that has ended and whose conversation Goober knows. */
function GoOn({ id, place }: { id: string } & Pick<PanelProps, "place">) {
  const { busy, problem, run } = useAction();
  return (
    <>
      <Button
        weight="main"
        busy={busy}
        onClick={() => run(() => goOnWith(areaOf(place), id))}
      >
        Go on with this conversation
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}

function Panel(props: PanelProps) {
  const { id, place, facts, shown, held, turned, close } = props;
  const terminal = terminalOf(id);
  useSeen(id, shown);
  const readAsked = useWayToAsked(id);
  const run = readRuns().get(id ?? "");
  const canGoOn = facts.over && run?.can_resume;
  const goOn = (
    <>
      {canGoOn && id !== null && <GoOn id={id} place={place} />}
      {readAsked && <Button onClick={readAsked}>{WHAT_IT_WAS_ASKED}</Button>}
    </>
  );
  if (terminal === null)
    return (
      <div className="empty">
        <p>
          {areRunsKnown()
            ? "This coding agent has no terminal any more."
            : "Looking for this coding agent."}
        </p>
        {goOn}
      </div>
    );
  return (
    <TerminalPane
      key={terminal}
      id={terminal}
      name={fullName(facts)}
      shown={shown}
      held={held}
      turned={turned}
      files={filesFor(props, terminal)}
      gone={run && goneOf(run, Date.now())}
      onClose={close}
    >
      {goOn}
    </TerminalPane>
  );
}

/** Only for one that is at work, or whose conversation can't go on later. */
const Closing = ({ id, facts, why, remove, done }: ClosingProps) => (
  <Confirm
    title={`End "\u2068${fullName(facts)}\u2069"?`}
    action="End it"
    run={async () => {
      await end(id);
      await remove();
    }}
    close={done}
  >
    <p>
      {why === "busy"
        ? "Something still goes on in it, and that ends too."
        : "Goober can't tell whether something still goes on in it. That would end too."}{" "}
      What it has changed in your files stays.{" "}
      {readRuns().get(id)?.can_resume
        ? 'You can go on with this conversation later: it is under "+".'
        : "Goober doesn't know which conversation this is, so it can't go on with it later."}
    </p>
  </Confirm>
);

/** Nothing is lost by it, because its conversation can go on. */
async function closeIfIdle(id: string): Promise<Doubt | undefined> {
  const run = readRuns().get(id);
  if (run !== undefined && goesOn(run)) {
    if (!AT_REST.has(run.state)) return "busy";
    if (!run.can_resume || !canPark(run.tool)) return "unknown";
    if (run.state !== "errored")
      try {
        // The engine decides, right before the end, so nothing can begin meanwhile.
        learnRun(await call("coding_run.park", { id }));
      } catch (error) {
        if (hasCode(error, "run_background_unknown")) return "unknown";
        if (BUSY.some((code) => hasCode(error, code))) return "busy";
        if (!hasCode(error, "run_not_running")) throw error;
      }
  }
  await end(id);
  return undefined;
}

const BUSY = ["run_busy", "run_has_background_work"];

async function end(id: string): Promise<void> {
  const terminal = terminalOf(id);
  if (terminal !== null) await terminals.closeTerminal(terminal);
}

registerKind({
  kind: KIND,
  facts,
  watch: watchBoth,
  Panel,
  keep: true,
  // The name of its terminal, and a next one gets it too.
  async rename(id, name) {
    const terminal = terminalOf(id);
    if (terminal !== null) await terminals.renameTerminal(terminal, name);
  },
  closeIfIdle,
  Closing,
  close: end,
});
