// The two pairs of limits as a user reads and types them: dollars for a key, and
// replies for a plan. Setup and the settings have it from here.

import type { SpendLimit } from "@goober/protocol";
import type { PlanLimit, Unit } from "../nav/data/limits.ts";
import { formatDollars, parseDollars, showDollars } from "./money.ts";

export type Limit = SpendLimit | PlanLimit;
/** The two that each pair has, by the names that the engine has for them. */
export type LimitName = "burst_ask" | "daily_stop";

export interface LimitCard {
  /** The name of the setting. */
  id: string;
  name: LimitName;
  label: string;
  note?: string;
  /** Around the field. */
  before?: string;
  after?: string;
  /** To begin with. Only a click of the user's makes it a limit. */
  suggested: Limit;
}

interface Counting {
  /** Where both pairs are on one page. */
  heading: string;
  cards: readonly [asks: LimitCard, stops: LimitCard];
  /** Undefined when it is no amount. */
  parse: (typed: string) => Limit | undefined;
  /** For the field. Empty without an amount. */
  format: (limit: Limit | null) => string;
  /** For reading. */
  show: (limit: Limit) => string;
  /** What to type instead of what is there. */
  wrong: string;
  /** When both are off. */
  nothingStops: string;
}

/** The most requests that a limit can be. */
const MOST = 100_000;

function parseReplies(typed: string): Limit | undefined {
  const text = typed.trim();
  if (!/^\d{1,6}$/.test(text)) return undefined;
  const requests = Number(text);
  return requests >= 1 && requests <= MOST ? { requests } : undefined;
}

const dollarsOf = (limit: Limit | null) =>
  limit !== null && limit !== "off" && "micro_usd" in limit
    ? limit.micro_usd
    : undefined;
const repliesOf = (limit: Limit | null) =>
  limit !== null && limit !== "off" && "requests" in limit
    ? limit.requests
    : undefined;

export const COUNTED: Readonly<Record<Unit, Counting>> = {
  replies: {
    heading: "On a plan",
    cards: [
      {
        id: "limits.plan.burst_requests",
        name: "burst_ask",
        label: "Ask me after",
        after: "replies in a row",
        suggested: { requests: 10 },
      },
      {
        id: "limits.plan.daily_requests",
        name: "daily_stop",
        label: "Stop after",
        after: "replies a day",
        suggested: { requests: 100 },
      },
    ],
    parse: parseReplies,
    format: (limit) => `${repliesOf(limit) ?? ""}`,
    show: (limit) => (limit === "off" ? "off" : `${repliesOf(limit)}`),
    wrong: "Enter a number from 1 to 100,000",
    nothingStops: "Both are off, so nothing stops replies on a plan.",
  },
  dollars: {
    heading: "With a key",
    cards: [
      {
        id: "limits.burst_ask",
        name: "burst_ask",
        label: "Ask me first",
        note: "When one message and its replies would pass this",
        before: "$",
        suggested: { micro_usd: 2_000_000 },
      },
      {
        id: "limits.daily_stop",
        name: "daily_stop",
        label: "Stop for the day",
        note: "Nothing more is sent until you raise it",
        before: "$",
        suggested: { micro_usd: 10_000_000 },
      },
    ],
    parse(typed) {
      const micro_usd = parseDollars(typed);
      return micro_usd === undefined ? undefined : { micro_usd };
    },
    format(limit) {
      const amount = dollarsOf(limit);
      return amount === undefined ? "" : formatDollars(amount);
    },
    show: (limit) =>
      limit === "off" ? "off" : showDollars(dollarsOf(limit) ?? 0),
    wrong: "Enter an amount such as 2.50, up to a million dollars",
    nothingStops: "Both limits are off, so nothing stops spending.",
  },
};

/** What a request is, for somebody who counts replies. */
export const COUNTS_AS =
  "Each time an agent looks something up in the project counts as one more reply.";

/** For the field: the words around it are not read out with it. */
export const fieldName = ({ label, after }: LimitCard): string =>
  `${label}, ${after ?? "dollars"}`;
