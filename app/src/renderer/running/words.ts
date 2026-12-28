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

/** "At work, 6 min". What waits has its mark from the engine, as in its tab. */
export function runWords(
  { state, changed_at }: Pick<CodingRun, "state" | "changed_at">,
  mark: WaitingMark | undefined,
  now: number,
): string {
  const does =
    mark === undefined
      ? // A newer engine can have states that are not here.
        (DOES[state] ?? DOES.unknown)
      : "waiting" in mark
        ? DOES.needs_you
        : "May be waiting for you";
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
