// Starting a coding tool in a tab of its own, and going on with one that has ended.
// Only for what the user does. Goober says nothing to the tool here: what it should
// do is typed into its terminal. A text of the user goes to one by a handoff, which
// shows it first.

import type { CodingRun, Place, TabKind } from "@goober/protocol";
import { explain, hasCode, Refusal } from "../../nav/data/problems.ts";
import { announce, toast } from "../../settings/parts/messages.ts";
import { call } from "../../shell/engine.ts";
import { addressOf } from "../../shell/routes.ts";
import * as terminals from "../../terminal/data.ts";
import { usualSize } from "../../terminal/emulator/view.ts";
import { lookIfOld } from "../../tools/found.ts";
import { nameOf, type Runnable } from "../../tools/names.ts";
import type { Area } from "../data/area.ts";
import { roomOnDisplay } from "../data/areas.ts";
import { goesOn, learnRun, readRuns } from "../data/runs.ts";
import { stackWith, tabFor } from "../layout/tree.ts";
import {
  checkRoom,
  type OpenWhere,
  openTab,
  planOpening,
} from "../open-tab.ts";

const RUN = "coding_run" satisfies TabKind;

/** The login shell looks for the tool first. A quick one needs no word for that. */
const SLOW_MS = 400;

/** What is on its way, so that an impatient second press starts no second one. */
const coming = new Set<string>();

async function once(
  key: string,
  says: string,
  job: () => Promise<void>,
): Promise<void> {
  if (coming.has(key)) {
    announce(says);
    return;
  }
  coming.add(key);
  let away = () => {};
  const timer = setTimeout(() => {
    away = toast({ text: says });
  }, SLOW_MS);
  try {
    await job();
  } finally {
    clearTimeout(timer);
    away();
    coming.delete(key);
  }
}

const sessionOf = (place: Place): string | undefined =>
  place !== "home" && "session" in place ? place.session : undefined;

/** What it will have room for, so that its program begins with that. */
function sizeFor(area: Area, where: OpenWhere) {
  const opened = planOpening(area, where);
  return (opened && roomOnDisplay(area, opened)) ?? usualSize;
}

async function show(area: Area, run: CodingRun, where: OpenWhere) {
  try {
    await openTab(RUN, run.id, where, { area });
  } catch (error) {
    // Another window took the last place meanwhile. It runs all the same.
    throw new Refusal(
      `${explain(error)} ${nameOf(run.tool)} runs, and is under "+", with what runs elsewhere.`,
    );
  }
}

/** Start one in the folder of the project, and take the user there. */
export async function startRun(
  area: Area,
  project: string,
  tool: Runnable,
  where: OpenWhere,
): Promise<void> {
  // Whatever stands in the way is said before anything runs.
  checkRoom(area, RUN);
  const key = `${project} ${tool}`;
  await once(key, `Starting ${nameOf(tool)}.`, async () => {
    const session = sessionOf(area.place);
    const answer = await call("coding_run.start", {
      project_id: project,
      ...(session === undefined ? {} : { session_id: session }),
      tool,
      ...sizeFor(area, where),
    });
    learnRun(answer);
    await show(area, answer.value, where);
  });
}

/** In a new terminal. The program waits there for what the user types. */
async function resume(
  id: string,
  room: typeof usualSize,
  shown?: (run: CodingRun) => Promise<void>,
): Promise<void> {
  const run = readRuns().get(id);
  if (run === undefined || goesOn(run)) return;
  await once(id, `Starting ${nameOf(run.tool)} again.`, async () => {
    const answer = await call("coding_run.resume", { id, ...room });
    learnRun(answer);
    await shown?.(answer.value);
    // Its last screen is of no use beside the new one.
    if (
      run.terminal_id !== null &&
      run.terminal_id !== answer.value.terminal_id
    )
      await terminals.closeTerminal(run.terminal_id).catch(() => {});
  });
}

/**
 * Go on with the conversation of one that has ended, in a new terminal. It keeps
 * its tab, or gets one `where` it has none.
 */
export async function goOnWith(
  area: Area,
  id: string,
  where: OpenWhere = "pane_in_use",
): Promise<void> {
  const run = readRuns().get(id);
  if (run === undefined || goesOn(run)) return;
  const { layout } = area.state();
  const tab = layout && tabFor(layout, { kind: RUN, ref: id });
  const stack = tab && layout && stackWith(layout, tab.id);
  if (tab === undefined) checkRoom(area, RUN);
  const room =
    layout && stack
      ? (roomOnDisplay(area, { layout, stack: stack.id }) ?? usualSize)
      : sizeFor(area, where);
  await resume(id, room, async (now) => {
    if (tab) await area.goTo(tab.id, true);
    else await show(area, now, where);
  });
}

/** At a time. Each looks for its tool in a login shell first. */
const AT_ONCE = 3;

/**
 * Go on with the conversations of several that have ended, each in the tab it has.
 * The user stays where they are. Answers with why one of them didn't start.
 */
export async function goOnWithAll(
  ids: readonly string[],
): Promise<ReadonlyMap<string, unknown>> {
  const left = [...ids];
  const failed = new Map<string, unknown>();
  const next = async (): Promise<void> => {
    const id = left.shift();
    if (id === undefined) return;
    try {
      await resume(id, usualSize);
    } catch (error) {
      failed.set(id, error);
    }
    await next();
  };
  await Promise.all(Array.from({ length: AT_ONCE }, next));
  return failed;
}

/** The codes after which only the page about the tools helps. */
const ABOUT_TOOLS = [
  "coding_tool_not_found",
  "coding_tool_silent",
  "coding_tool_too_old",
  "codex_version_unsupported",
];

/** Say why nothing was started, with the way to where it can be put right. */
export function tellWhyNot(tool: string, error: unknown): void {
  if (!ABOUT_TOOLS.some((code) => hasCode(error, code))) {
    toast({ text: explain(error) });
    return;
  }
  if (tool === "claude" || tool === "codex") lookIfOld(tool);
  const name = nameOf(tool);
  const text = hasCode(error, "coding_tool_not_found")
    ? `Goober doesn't find ${name} on this Mac.`
    : hasCode(error, "coding_tool_silent")
      ? `Goober asked ${name} for its version and got no answer.`
      : `This version of ${name} doesn't work with Goober. An update helps.`;
  toast({
    text,
    link: { label: "Coding tools", href: addressOf("settings", "tools") },
  });
}
