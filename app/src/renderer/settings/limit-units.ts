// The two pairs of limits as a user reads and types them: dollars for a key, and
// requests for a plan. Setup and the settings have it from here.

import { CHAT_LIMITS, type PlanLimit, type SpendLimit } from "@goober/protocol";
import type { Unit } from "../nav/data/limits.ts";
import { formatDollars, parseDollars, showDollars } from "./money.ts";

export type Limit = SpendLimit | PlanLimit;
/** The two that each pair has, by the names that the engine has for them. */
export type LimitName = "burst_ask" | "daily_stop";

export interface LimitCard {
  /** The name of the setting. */
  id: string;
  name: LimitName;
  /** One sentence, with the field in the middle of it. */
  label: string;
  before?: "$";
  after: string;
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
const { planRequests: MOST } = CHAT_LIMITS;

function parseRequests(typed: string): Limit | undefined {
  const text = typed.trim();
  if (!/^\d{1,6}$/.test(text)) return undefined;
  const requests = Number(text);
  return requests >= 1 && requests <= MOST ? { requests } : undefined;
}

/** With the comma that a long number needs. */
export const inFull = (count: number): string => count.toLocaleString("en");

const dollarsOf = (limit: Limit | null) =>
  limit !== null && limit !== "off" && "micro_usd" in limit
    ? limit.micro_usd
    : undefined;
const requestsOf = (limit: Limit | null) =>
  limit !== null && limit !== "off" && "requests" in limit
    ? limit.requests
    : undefined;

export const COUNTED: Readonly<Record<Unit, Counting>> = {
  requests: {
    heading: "On a plan",
    // To start with, and not from what anybody used: a reply that reads files
    // takes a few requests, and never more than eleven.
    cards: [
      {
        id: "limits.plan.burst_requests",
        name: "burst_ask",
        label: "Ask me after",
        after: "requests for one message",
        suggested: { requests: 20 },
      },
      {
        id: "limits.plan.daily_requests",
        name: "daily_stop",
        label: "Stop after",
        after: "requests a day",
        suggested: { requests: 300 },
      },
    ],
    parse: parseRequests,
    format: (limit) => `${requestsOf(limit) ?? ""}`,
    show: (limit) => (limit === "off" ? "off" : inFull(requestsOf(limit) ?? 0)),
    wrong: "Enter a number from 1 to 100,000",
    nothingStops: "Both are off, so nothing stops requests to a plan.",
  },
  dollars: {
    heading: "With a key",
    cards: [
      {
        id: "limits.burst_ask",
        name: "burst_ask",
        label: "Ask me after",
        before: "$",
        after: "for one message",
        suggested: { micro_usd: 2_000_000 },
      },
      {
        id: "limits.daily_stop",
        name: "daily_stop",
        label: "Stop after",
        before: "$",
        after: "a day",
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

/** What a request is, where the user chooses how many. */
export const COUNTS_AS =
  "A reply is one request, and each time an agent looks at files for it is one more.";

/** For the field: the words around it are not read out with it. */
export const fieldName = ({ label, before, after }: LimitCard): string =>
  `${label}, ${before ? "dollars " : ""}${after}`;
