// What Goober says around the items. What an item is and what waits because of
// it are the engine's words. What agents and tools wrote comes in as a name or a
// quote and never makes up a sentence of its own.

import type {
  CodingQuestionAbout,
  Decision,
  DecisionWriter,
  InboxAnswer,
  InboxItem,
  InboxKind,
  SuggestionKind,
  Workspace,
} from "@goober/protocol";
import { ago } from "../home/when.ts";
import { roundDollars } from "../settings/money.ts";
import { nameOf, withName } from "../tools/names.ts";

const NUMBERS = [
  "One",
  "Two",
  "Three",
  "Four",
  "Five",
  "Six",
  "Seven",
  "Eight",
  "Nine",
  "Ten",
];

/** How many wait for an answer, and how many are only good to know. */
export interface Tally {
  waiting: number;
  toSee: number;
}

const inWords = (count: number): string =>
  NUMBERS[count - 1] ?? count.toLocaleString("en");

/** The number is the engine's, and everything that has it says the same. */
export function headline({ waiting, toSee }: Tally): string {
  const things = (count: number) =>
    `${inWords(count)} ${count === 1 ? "thing" : "things"}`;
  if (waiting === 0)
    return toSee === 0
      ? "Nothing is waiting for you"
      : `${things(toSee)} to look at`;
  const waits = `${things(waiting)} ${waiting === 1 ? "is" : "are"} waiting for you`;
  if (toSee === 0) return waits;
  return `${waits}, and ${inWords(toSee).toLowerCase()} to look at`;
}

/** The same in the top bar, where there is little room. */
export const inShort = ({ waiting, toSee }: Tally) => ({
  waiting: waiting > 0 ? `${waiting.toLocaleString("en")} waiting` : undefined,
  toSee: toSee > 0 ? `${toSee.toLocaleString("en")} to look at` : undefined,
});

/** Nobody waits for these. They are good to know, so they are not amber. */
const QUIET: ReadonlySet<InboxKind> = new Set([
  "tasks_suggested",
  "run_failed",
  "run_cut_off",
  "run_finished",
]);

export const isQuiet = ({ kind }: Pick<InboxItem, "kind">): boolean =>
  QUIET.has(kind);

/** `open` is how many there are in all, when not all of them are here: the last ones. */
export function tallyOf(
  items: readonly InboxItem[],
  open: number = items.length,
): Tally {
  const waiting = items.filter((item) => !isQuiet(item)).length;
  return { waiting, toSee: Math.max(0, open - waiting) };
}

/** What kind of thing it is, with the name of the coding tool that it is about. */
export const titleOf = ({
  title,
  about,
}: Pick<InboxItem, "title" | "about">): string => withName(title, about.tool);

/** Before the numbers, or instead of them. */
export function changedSince(
  kind: Workspace["kind"],
  isAnything: boolean,
): string {
  const since =
    kind === "worktree" ? "since the work began" : "since the last commit";
  return isAnything ? `Changed ${since}:` : `Nothing has changed ${since}.`;
}

export const SEE_CHANGES = "See changes";

/** Several of these at once are what is left of a restart. */
export const cutOffTogether = (count: number, isMore: boolean): string =>
  `${NUMBERS[count - 1] ?? count.toLocaleString("en")} ${isMore ? "more " : ""}coding tools ended in the middle of their work`;

export const GO_ON = "Go on with it";
/** `of` is how many there are in all. */
export const goOnWithThem = (count: number, of: number): string => {
  const number = (
    NUMBERS[count - 1] ?? count.toLocaleString("en")
  ).toLowerCase();
  if (count < of) return `Go on with ${number} of them`;
  return count === 2 ? "Go on with both" : `Go on with all ${number}`;
};
/** Nothing is said to them, so they do nothing yet. */
export const goesOnAgain = (count: number): string =>
  count === 1
    ? "It is open again, and waits for what you type."
    : `${NUMBERS[count - 1] ?? count.toLocaleString("en")} coding tools are open again. Each waits for what you type.`;

/** On the row of a project. A single one is said as it is on Home. */
export const inProject = (items: readonly InboxItem[]): string =>
  items.length === 1 && items[0] !== undefined
    ? titleOf(items[0])
    : headline(tallyOf(items));

/** Command and U where there is nowhere to go. */
export const NOTHING = "Nothing is waiting for you.";
export const NOTHING_ELSE = "Nothing else is waiting for you.";
/** For whoever clicked on a notification. */
export const IS_OVER = "This doesn't wait for you any more.";
export const NOT_SHOWN =
  "macOS doesn't show Goober's notifications. You can allow them in System Settings, under Notifications.";
export const NEXT_LATER = "Goober takes you to what waits once this is closed.";

/** Above the items of each class. */
export const GROUPS: Readonly<Record<number, string>> = {
  1: "Work has stopped",
  2: "Blocked until you fix it",
  3: "Can wait",
};

/** After what waits: "for 12 min", "since yesterday". */
export function waiting(since: number, now: number): string {
  const long = ago(since, now);
  if (long === "now") return "since just now";
  return /^\d/.test(long) ? `for ${long}` : `since ${long}`;
}

const isSame = (a: DecisionWriter, b: DecisionWriter): boolean =>
  a.kind === b.kind &&
  a.agent_id === b.agent_id &&
  a.pairing_id === b.pairing_id;

/** Whether whoever asked has also written all of the answers. */
export const isByOne = ({ asked_by, answers }: Decision): boolean =>
  answers.every(({ written_by }) => isSame(written_by, asked_by));

export const wroteAll = (count: number): string =>
  count === 2 ? "wrote both answers" : `wrote all ${count} answers`;

const or = new Intl.ListFormat("en", { type: "disjunction" });
const all = new Intl.ListFormat("en");
/** "Margo and Finch". */
export const and = (names: readonly string[]): string => all.format(names);
const numbers = (count: number): string[] =>
  Array.from({ length: count }, (_, at) => String(at + 1));

/** What the number keys do, before and after there was time to read. */
export const KEYS = {
  ready: (count: number) => `Press ${or.format(numbers(count))} to choose.`,
  early: (count: number) =>
    `${and(numbers(count))} work once all of this was in view for a moment.`,
  /** What costs money takes a click. */
  off: (name: string) =>
    `Click an answer. The number keys are off while ${name} goes on with it.`,
} as const;

/** A click that came before anybody could see what it was on. */
export const TOO_EARLY =
  "That was too soon to count, so nothing was answered. Press it again.";

/** After what the engine says that a choice does, where agents are told. */
export const NOBODY_GOES_ON = "They go on when you write to them.";

/** After what was answered, when somebody does. */
export const goesOnWithIt = (name: string): string =>
  `${name} goes on with it.`;

/** Under what a coding tool asks. That its terminal takes it is said above. */
export const ANSWER_THERE = "Goober never answers this for you.";
export const NOT_SAID =
  "It didn't say what it asks. Its terminal has all of it.";

const ABOUT: Record<CodingQuestionAbout, string> = {
  command: "wants to run this command",
  file: "asks about this file",
  url: "wants to open this address",
  question: "asks this",
};

/** What is quoted below it. */
export const asks = (
  tool: string | null,
  about: CodingQuestionAbout | null,
): string =>
  `${tool === null ? "The coding agent" : nameOf(tool)} ${ABOUT[about ?? "question"]}`;

/** On a line of its own with each suggested task. */
export const CHANGES: Record<SuggestionKind, string> = {
  add: "New",
  replace: "Changed",
  drop: "To drop",
};

/** The button that spends, with what it can cost. */
export const spends = (label: string, most: number | null): string =>
  most === null
    ? `${label}, at an unknown price`
    : `${label}, for ${roundDollars(most)} at most`;

/** When the answer came too late, and when it changed before there was one. */
export const CHANGED = {
  tried:
    "This changed before your answer arrived, so nothing was answered. This is how it is now.",
  later:
    "This changed at the same moment, so it wasn't put off. This is how it is now.",
  dismissed:
    "This changed at the same moment, so it wasn't dismissed. This is how it is now.",
  read: "This has changed since you opened it. This is how it is now.",
} as const;

export const OVER = {
  tried: "Nothing was answered, because this doesn't wait any more.",
  later: "Nothing was put off, because this doesn't wait any more.",
  dismissed: "This was over already, so there was nothing to dismiss.",
  read: "This doesn't wait any more. It was answered or put off somewhere else, or it ended.",
} as const;

export const dismissAll = (count: number): string =>
  count === 2
    ? "Dismiss both"
    : `Dismiss all ${(NUMBERS[count - 1] ?? count.toLocaleString("en")).toLowerCase()}`;
/** Once a coding tool that is over is off the list. `where` is its project. */
export const dismissed = (where: string | undefined): string =>
  where === undefined
    ? "Dismissed."
    : `Dismissed. What it did is still in ${where}.`;
export const dismissedAll = (count: number): string =>
  `${NUMBERS[count - 1] ?? count.toLocaleString("en")} dismissed. What they did is still in their projects.`;

/** After "Back at 4:08 PM", once something is put off. */
export const UNDER_LATER = "Until then it is under Later.";

/** Beside the headings of what isn't in the number. */
export const NOT_COUNTED = {
  later: "Not counted until they are back",
  news: "Nothing here needs an answer",
} as const;

/** What became of an answer. `who` is the agent that it is about. */
export function done(
  { kind }: InboxItem,
  answer: InboxAnswer,
  who: string,
): string {
  if (typeof answer === "object") return `You chose answer ${answer.choose}.`;
  switch (answer) {
    case "go_on":
      if (kind === "burst_day_limit")
        return `Goober tries again for ${who}. If your limit still holds, it is back on the list.`;
      return kind === "plan_used_up"
        ? `Goober tries again for ${who}. If your plan is still used up, it is back on the list.`
        : `${who} goes on.`;
    case "stop":
      return "This round is over. The replies that are there stay.";
    case "run_setup_again":
      return "The setup is running again.";
  }
}
