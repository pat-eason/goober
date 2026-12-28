// What the work area says about a tab. Each sentence is one of a closed list, so
// nothing that a tool, an agent or a file wrote is ever in one.

import type { TabKind, UnsureWhy, WaitingMark } from "@goober/protocol";
import { KIND_WORDS } from "./kinds/icon.tsx";
import { fullName, type TabFacts } from "./kinds/kinds.ts";
import type { Side } from "./layout/panes.ts";

const WAITS = {
  run_asks: "The coding tool is asking you something.",
  burst_asks: "An agent is waiting for your answer to go on.",
  decision_open: "A decision here waits for you.",
} as const;

const UNSURE: Readonly<Record<UnsureWhy, string>> = {
  not_reported:
    "No report from the tool yet, so Goober can't tell whether this waits. Its terminal shows it.",
  silent:
    "Nothing from the tool for a while, so Goober can't tell whether this waits.",
  stopped: "Its program is stopped, so nothing goes on here.",
  untracked:
    "No report from the tool, so Goober can't tell whether this waits.",
  not_live: "Goober can't tell whether this still goes on.",
};

const ANY_WAITS = "Something here waits for you.";
const ANY_UNSURE = UNSURE.untracked;

/** The second line of a tooltip. Undefined when there is nothing to say. */
export function sentenceOn(mark: WaitingMark | undefined): string | undefined {
  if (mark === undefined) return undefined;
  // A newer engine can have reasons that are not here.
  return "waiting" in mark
    ? (WAITS[mark.waiting.why] ?? ANY_WAITS)
    : (UNSURE[mark.unsure.why] ?? ANY_UNSURE);
}

/** Of one that is over. */
export const endedWords = ({ status }: Pick<TabFacts, "status">): string =>
  status === undefined ? "ended" : `ended with exit status ${status}`;

/** So that no mark and no colour has to say it alone. */
export function stateWords(
  facts: TabFacts,
  mark: WaitingMark | undefined,
): string | undefined {
  if (mark !== undefined)
    return "waiting" in mark ? "waiting for you" : "may be waiting for you";
  if (facts.over) return endedWords(facts);
  return facts.works ? "at work" : undefined;
}

/**
 * "Terminal 2" and "Plan" say it already. What a coding tool calls
 * its own tab says least of all which tool that is.
 */
const kindWord = (kind: TabKind, { name, given }: TabFacts) =>
  given
    ? given.by
    : name.startsWith(KIND_WORDS[kind])
      ? undefined
      : KIND_WORDS[kind];

/** Below a name that the user has not given and Goober neither. */
export const saidBy = ({ by, last }: NonNullable<TabFacts["given"]>): string =>
  last ? `Last named by ${by}.` : `Named by ${by}.`;

const inOne = (...parts: (string | undefined)[]): string =>
  parts.filter((part) => part !== undefined).join(", ");

/** What a screen reader says of a tab, with what others see as a mark. */
export function spokenName(
  kind: TabKind,
  facts: TabFacts,
  mark: WaitingMark | undefined,
): string {
  const name = fullName(facts);
  const [what, state] = [kindWord(kind, facts), stateWords(facts, mark)];
  // How it ended is written behind its name. So it is said in that order, for
  // whoever says to the Mac what to click.
  const isWritten = facts.over && mark === undefined;
  return isWritten ? inOne(name, state, what) : inOne(name, what, state);
}

/**
 * The same of an entry in a list, which shows its state in words. These come in
 * the order that they are seen in, for whoever says to the Mac what to click.
 */
export function spokenEntry(
  kind: TabKind,
  facts: TabFacts,
  mark: WaitingMark | undefined,
): string {
  const name = fullName(facts);
  return inOne(name, stateWords(facts, mark), kindWord(kind, facts));
}

export const countOf = (count: number, one: string, many: string): string =>
  `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/**
 * Which pane it is, for each one whose tab in front has the same name as that of
 * another. Two agents of one tool do, until somebody names them. The numbers are
 * those in the list of open tabs.
 */
export const paneWords = (
  fronts: readonly (string | undefined)[],
): (string | undefined)[] =>
  fronts.map((name, index) =>
    name !== undefined && fronts.filter((it) => it === name).length > 1
      ? `in pane ${index + 1}`
      : undefined,
  );

/** After "Goes" or "Moved". */
export const besideWords = (side: Side, name: string): string =>
  ({
    left: `to the left of ${name}`,
    right: `to the right of ${name}`,
    top: `above ${name}`,
    bottom: `below ${name}`,
  })[side];

export const outsideWords = (side: Side): string =>
  ({
    left: "along the left side",
    right: "along the right side",
    top: "along the top",
    bottom: "along the bottom",
  })[side];
