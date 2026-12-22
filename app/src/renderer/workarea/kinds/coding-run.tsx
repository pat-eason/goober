// A coding tool at work, in the terminal that Goober started it in. It is called
// by the tool's name until the user names it. What it does and whether it is
// over is the engine's to say, and so is whether it waits: see data/marks.ts.

import type { CodingRunState, TabKind } from "@goober/protocol";
import { TOOL_NAMES } from "../../settings/tools.tsx";
import * as terminals from "../../terminal/data.ts";
import { TerminalPane } from "../../terminal/pane.tsx";
import { areRunsKnown, goesOn, readRuns, watchRuns } from "../data/runs.ts";
import { useSeen } from "../data/seen.ts";
import {
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";
import { ownName } from "./names.ts";

const KIND: TabKind = "coding_run";

const AT_WORK: ReadonlySet<CodingRunState> = new Set([
  "starting",
  "working",
  "working_background",
]);

const terminalOf = (run: string | null): string | null =>
  readRuns().get(run ?? "")?.terminal_id ?? null;

export const nameOfTool = (tool: string): string =>
  (TOOL_NAMES as Record<string, string>)[tool] ?? "Coding agent";

function facts(id: string | null): TabFacts {
  const run = readRuns().get(id ?? "");
  const own = ownName(terminals.all().get(terminalOf(id) ?? "")?.name);
  const name = own ?? nameOfTool(run?.tool ?? "");
  if (run === undefined && !areRunsKnown()) return { name, closes: "not_now" };
  return run !== undefined && goesOn(run)
    ? { name, works: AT_WORK.has(run.state), closes: "not_now" }
    : { name, over: true, closes: "at_once" };
}

function Panel({ id, facts, shown, held, turned, close }: PanelProps) {
  const terminal = terminalOf(id);
  useSeen(id, shown);
  if (terminal === null)
    return (
      <p className="empty">
        {areRunsKnown()
          ? "This coding agent has no terminal any more."
          : "Looking for this coding agent."}
      </p>
    );
  // Whoever offers to go on with one that is over puts that into the pane, as
  // its children.
  return (
    <TerminalPane
      key={terminal}
      id={terminal}
      name={fullName(facts)}
      shown={shown}
      held={held}
      turned={turned}
      onClose={close}
    />
  );
}

registerKind({
  kind: KIND,
  facts,
  watch(changed) {
    const stops = [watchRuns(changed), terminals.watch(changed)];
    return () => {
      for (const stop of stops) stop();
    };
  },
  Panel,
  keep: true,
  // The name of its terminal, and a next one gets it too.
  async rename(id, name) {
    const terminal = terminalOf(id);
    if (terminal !== null) await terminals.renameTerminal(terminal, name);
  },
  async close(id) {
    const terminal = terminalOf(id);
    if (terminal !== null) await terminals.closeTerminal(terminal);
  },
  stays:
    "This tab stays while its coding agent goes on. End the agent in its terminal first.",
});
