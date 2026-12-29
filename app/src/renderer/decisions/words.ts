// What Goober says around a decision. What agents and tools wrote comes in as a
// quote with its writer, and never makes up a sentence. People call one
// "Decision 3". A number with a # is a task.

import type { ReplyPrice } from "@goober/protocol";
import { and } from "../inbox/words.ts";
import { roundDollars, showDollars } from "../settings/money.ts";

export const nameOf = (number: number): string => `Decision ${number}`;
export const NOUNS = ["decision", "decisions"] as const;

/** Of a project as a whole, in its settings and in the plans of its sessions. */
export const DECISIONS = {
  title: "Decisions",
  setting: "Let agents ask for decisions",
  what: "When it is up to you how work goes on, the agent ends its message with a question and the answers to choose from.",
  looking: "Looking for the decisions.",
  empty:
    "No decisions yet. When something is up to you, an agent asks in the conversation, and your answer is kept here.",
  emptyOff:
    "No decisions yet. Agents don't ask for any in this project. You can write one down yourself.",
  emptyClosed: "There is no decision in this plan.",
} as const;

export const CARD = {
  asks: "asks you to decide",
  /** Once there is an answer, and that can be changed. */
  asked: "asked you to decide",
  /** The user has written it down, so nobody asks. */
  own: "You wrote this down to decide",
  /** While the message is being written. */
  isComing: (name: string) => `${name} has a question for you`,
  choose: (position: number) => `Choose answer ${position}`,
  instead: (position: number) => `Choose answer ${position} instead`,
  yours: "Your answer",
  /** Below the answers, before there is one. */
  isTold: (agents: readonly string[]) =>
    agents.length === 0
      ? "Later builds from this plan are told your answer."
      : `Goober tells ${and(agents)} your answer, and later builds from this plan.`,
  nobodyThere:
    "This was asked in no conversation, so no agent is told. Later builds from this plan are.",
  letGo:
    "This was asked in a thread that you let go, so no agent is told your answer.",
  closed: "The agents are told when you open the session again.",
} as const;

export const WAYS = {
  own: "Write your own answer",
  drop: "Drop it",
  reopen: "Open it again",
  change: "Change",
  answer: "Answer now",
  close: "Close",
  edit: "Edit",
  keep: "Keep in the plan",
  more: (number: number) => `More for ${nameOf(number)}`,
} as const;

/** In the plan, below the question. */
export const LINE = {
  asks: "asks this.",
  asked: "asked this.",
  own: "You wrote this down.",
  decided: (when: string) => `Decided ${when}.`,
  put: (until: string | undefined) =>
    until === undefined ? "Put off until it changes." : `Put off ${until}.`,
} as const;

/** Those whose thread was let go after the user had decided them. */
export const ASIDE = {
  title: "Set aside",
  why: (of: number) =>
    of === 1
      ? "You decided this in a thread that you let go later, so no build is told of it."
      : "You decided these in threads that you let go later, so no build is told of them.",
} as const;

export const DROPPED = {
  title: "Dropped",
  why: "They need no answer, and nobody is told of them any more.",
} as const;

export const FORM = {
  begin: "Write a decision",
  question: "Question",
  note: "One line. You answer it later, or right away.",
  answer: (position: number) => `Answer ${position}`,
  more: "Add an answer",
  remove: (position: number) => `Remove answer ${position}`,
  add: "Add the question",
  save: "Save",
  saveOver: "Save over it",
  cancel: "Cancel",
  name: (number: number) => `Change ${nameOf(number)}`,
  noQuestion: "Write the question first.",
  noAnswers: "A question needs two answers at least.",
  isAdded: (number: number) => `Added as ${nameOf(number)}.`,
  isSaved: (number: number) => `${nameOf(number)} is changed.`,
  notAdded: "Not added.",
  notSaved: "Not saved.",
  changed: "This was changed while you wrote. It says now:",
  tried: "It changed before your click arrived, so nothing was saved.",
  isGone: (number: number) =>
    `${nameOf(number)} isn't open any more, so what you were changing has no place. You wrote:`,
  forget: "Throw this away",
} as const;

export const MOVED = {
  what: (number: number) => `Move ${nameOf(number)} to another plan`,
  isIn: (number: number, plan: string | undefined) =>
    plan === undefined
      ? `${nameOf(number)} is in no plan now.`
      : `${nameOf(number)} is in the plan of ${plan} now.`,
} as const;

export const OWN = {
  label: "Your answer",
  note: "One line. The agents are told that you wrote it.",
  give: "Choose this answer",
  cancel: "Cancel",
} as const;

export const goesOn = (name: string): string =>
  `Let ${name} go on with your answer`;

/** Below that. It is for the whole reply, with everything that is read for it. */
export function priceOf({
  on_plan,
  most_micro_usd: most,
  asks_at_micro_usd: asksAt,
}: ReplyPrice): string {
  if (on_plan) return "Your plan pays for the reply.";
  if (most === null) {
    const unknown = "Nobody has told Goober what this model costs.";
    return asksAt === null
      ? unknown
      : `${unknown} It asks you again at ${showDollars(asksAt)}.`;
  }
  // What a long reply could cost in the end is many times that, and nobody pays it
  // without being asked.
  return asksAt !== null && asksAt < most
    ? `The reply costs ${showDollars(asksAt)} at most, unless you allow more.`
    : `The reply costs ${roundDollars(most)} at most.`;
}

export const NOW = {
  decided: "You decided",
  dropped: "You dropped this question",
  letGo: "This went with its thread",
  waits: "Waits for your answer",
  later: (until: string | undefined) =>
    until === undefined ? "Put off until it changes" : `Put off ${until}`,
  deleted: "What was asked here was deleted for good.",
} as const;

export const DONE = {
  chosen: (position: number) => `You chose answer ${position}.`,
  own: "Your own answer counts now.",
  reopened: "It is open again.",
  dropped: "You dropped the question.",
  kept: "It is in the plan again, and later builds are told.",
} as const;

/** The same, when somebody else was faster. */
export const STALE =
  "This changed before your click arrived, so nothing was done. This is how it is now.";

/** Under the answers of one that is decided already. */
export const AGAIN = {
  told: "The agents are told that your earlier answer no longer counts. What they have done with it stays.",
  builds: (count: number) =>
    count === 1
      ? "One build was given the answer that counts now. That stays as it is."
      : `${count} builds were given an answer of this. That stays as it is.`,
} as const;

/** In the conversation, from Goober. The question comes right after it. */
export const TOLD = {
  decided: "You decided:",
  changed: "You changed your answer, so the earlier one no longer counts:",
  reopened: "You opened this again, so nothing is decided until you answer:",
  dropped: "You dropped this question, so no answer to it counts:",
} as const;

/** The same when the answer is right above it. */
export const TOLD_ABOVE = {
  only: "told the agents your answer",
  goesOn: (name: string) => `asked ${name} to go on with your answer`,
} as const;

/** Below a message with a question that is no decision of its own. */
export const BELOW = {
  other: "It had other answers this time:",
  /** A question that found no room, or that is not in the form that Goober reads. */
  answerInChat: "You can answer it in a message.",
  /** Before the words of the agent. */
  would: "It would take:",
} as const;
