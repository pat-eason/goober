// What a coding tool in the list of everything that runs is doing, in words.

import type { CodingRun, CodingRunState, WaitingMark } from "@goober/protocol";
import { ago } from "../home/when.ts";

const DOES: Readonly<Record<CodingRunState, string>> = {
  starting: "Starting",
  idle: "Ready for you",
  working: "At work",
  needs_you: "Asking you something",
  done: "Done",
  working_background: "At work in the background",
  errored: "Stopped by an error",
  unknown: "No report from the tool",
  parked: "Can go on",
  ended: "Can go on",
  lost: "Can go on",
};

/**
 * What it does, for everybody who says that in words of their own. What waits has its
 * mark from the engine, as in its tab, and that goes before the state.
 */
export function doing(
  state: CodingRunState,
  mark: WaitingMark | undefined,
): CodingRunState | "may_wait" {
  if (mark !== undefined) return "waiting" in mark ? "needs_you" : "may_wait";
  // A newer engine can have states that are not here.
  return state in DOES ? state : "unknown";
}

/** "At work, 6 min". */
export function runWords(
  { state, changed_at }: Pick<CodingRun, "state" | "changed_at">,
  mark: WaitingMark | undefined,
  now: number,
): string {
  const now_does = doing(state, mark);
  const does =
    now_does === "may_wait" ? "May be waiting for you" : DOES[now_does];
  const since = ago(changed_at, now);
  return since === "now" ? does : `${does}, ${since}`;
}

/**
 * "At work, 6 min, Claude Code", for one whose name doesn't say which it is. The
 * end can be cut, so what it does is first.
 */
export const withTool = (words: string, tool: string | undefined): string =>
  tool === undefined ? words : `${words}, ${tool}`;

/** In place of the tool, when the name is what the tool says that it works on. */
export const namedBy = (tool: string): string => `named by ${tool}`;

/** "just now", "6 min", "yesterday". */
export function sinceWords(at: number, now: number): string {
  const since = ago(at, now);
  return since === "now" ? "just now" : since;
}

/** With a capital at its beginning, as every row has. */
export const startOf = (words: string): string =>
  words.charAt(0).toUpperCase() + words.slice(1);

const ASKS: readonly string[] = ["needs_you"];
/** It is at work, and can change files. */
export const WORKS: readonly string[] = [
  "starting",
  "working",
  "working_background",
];
const IS_DONE: readonly string[] = ["done", "errored"];

/** A line can break between two of these, and not in one. */
const together = (words: string) => words.replaceAll(" ", "\u00a0");

/**
 * Above the list. "Waiting" is not one of the words: at the top of the window that
 * is the number of everything, with the ones that are done.
 */
export function sumWords(states: readonly CodingRunState[]): string {
  const count = (of: readonly string[]) =>
    states.filter((state) => of.includes(state)).length;
  const parts = [
    [count(ASKS), "asking you something"],
    [count(IS_DONE), "done"],
    [count(WORKS), "at work"],
  ] as const;
  const said = parts.filter(([number]) => number > 0);
  return said.length === 0
    ? "No coding tool is at work."
    : `${said.map(([number, what]) => together(`${number} ${what}`)).join(", ")}.`;
}

// Where the terminals of the home folder are, and there is none -----------------------

/** A tool has stopped for an answer. That is what somebody comes for. */
export const TOOL_ASKS = {
  title: (tool: string) => `${tool} waits for your answer`,
  works: "It works",
  on: "on",
  in: "in",
  stopped: "It has stopped until you answer.",
  go: "Go to its terminal",
  other: "New terminal in your home folder",
} as const;

export const TOOLS_RUN = {
  title: (count: number) =>
    count === 1
      ? "A coding tool is running in a project"
      : "Coding tools are running in your projects",
  text: "Choose one on the left to see it. You can also have a terminal in your home folder. It keeps running when you go somewhere else or close this window.",
} as const;
