// What Goober says around a decision. What agents and tools wrote comes in as a
// quote with its writer, and never makes up a sentence. People call one
// "Decision 3". A number with a # is a task.

import type { ReplyPrice } from "@goober/protocol";
import { and } from "../inbox/words.ts";
import { roundDollars, showDollars } from "../settings/money.ts";

export const nameOf = (number: number): string => `Decision ${number}`;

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
} as const;

export const OWN = {
  label: "Your answer",
  note: "One line. The agents are told that you wrote it.",
  give: "Choose this answer",
  cancel: "Cancel",
} as const;

export const goesOn = (name: string): string => `Then let ${name} go on`;

/** Below that. It is for the whole reply, with everything that is read for it. */
export function priceOf({
  on_plan,
  most_micro_usd: most,
  asks_at_micro_usd: asksAt,
}: ReplyPrice): string {
  if (on_plan) return "Your plan pays for the reply.";
  const costs =
    most === null
      ? "Nobody has told Goober what this model costs."
      : `The reply costs ${roundDollars(most)} at most.`;
  return asksAt === null
    ? costs
    : `${costs} Goober asks you again at ${showDollars(asksAt)}.`;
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

/** Below a message with a question that is no decision of its own. */
export const BELOW = {
  other: "It had other answers this time:",
  /** A question that found no room. */
  answerInChat: "You can answer it in a message.",
} as const;
