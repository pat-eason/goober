// What a pull request comes down to, in a few words. The sentence about its checks
// is the engine's. What is here says the same with less room, puts a time on it, and
// has the words around it.
//
// Nothing here says that a pull request is ready. GitHub can have reasons that
// nobody was told.

import type { PrCheck, PrCounts, PrRead, PullRequest } from "@goober/protocol";
import { onDay } from "../../home/when.ts";
import { tailOf } from "../tail.ts";

export const PULL_REQUEST = "Pull request";

/** What the engine's notice leaves to whoever shows it. */
export const ASKS = {
  often:
    "It asks about once a minute, and only while you can see the answer. It changes nothing at GitHub.",
} as const;

/** The worst that is known comes first, as in the engine's sentence. */
export type Outcome =
  | "failed"
  | "unknown"
  | "running"
  | "canceled"
  | "conflicts"
  | "changes"
  | "passed"
  | "skipped"
  | "unchecked"
  | "none"
  | "merged"
  | "closed";

function ofChecks(counts: PrCounts): Outcome {
  const { fail, unknown, pending, cancel, pass, skipping } = counts;
  if (fail > 0) return "failed";
  if (unknown > 0) return "unknown";
  if (pending > 0) return "running";
  if (cancel > 0) return "canceled";
  if (pass > 0) return "passed";
  return skipping > 0 ? "skipped" : "unchecked";
}

/**
 * Checks that have all passed say nothing about conflicts, or about somebody who
 * wants something changed. So where there is room for one thing it is that.
 */
export function outcomeOf({ pull_request, checks }: PrRead): Outcome {
  if (pull_request === null) return "none";
  const { state, mergeable, merge_state, review } = pull_request;
  if (state !== "open") return state;
  const outcome = checks === null ? "unknown" : ofChecks(checks.counts);
  if (!["passed", "skipped", "unchecked"].includes(outcome)) return outcome;
  if (mergeable === "no" || merge_state === "conflicts") return "conflicts";
  return review === "changes_requested" ? "changes" : outcome;
}

const allOf = (counts: PrCounts): number =>
  Object.values(counts).reduce((sum, each) => sum + each, 0);

const number = (count: number): string => count.toLocaleString("en");

/** For the button in the top bar. */
export function shortWords(read: PrRead): string {
  const outcome = outcomeOf(read);
  const counts = read.checks?.counts;
  switch (outcome) {
    case "failed":
      return `${number(counts?.fail ?? 0)} failed`;
    case "running": {
      const all = counts ? allOf(counts) : 0;
      return `${number(all - (counts?.pending ?? 0))} of ${number(all)} done`;
    }
    case "canceled":
      return `${number(counts?.cancel ?? 0)} canceled`;
    default:
      return SHORT[outcome];
  }
}

const SHORT: Readonly<
  Record<Exclude<Outcome, "failed" | "running" | "canceled">, string>
> = {
  unknown: "Unknown",
  conflicts: "Has conflicts",
  changes: "Changes requested",
  passed: "Passed",
  skipped: "Skipped",
  unchecked: "No checks",
  none: "No pull request",
  merged: "Merged",
  closed: "Closed",
};

/**
 * The first line. It is the engine's sentence, except where there is no pull
 * request: then the engine says why below it, in a sentence that begins the same.
 */
export const firstLine = ({ pull_request, summary }: PrRead): string =>
  pull_request === null ? "No pull request yet" : summary;

/** Before the branch that it is for. */
export function stateWords({ state }: PullRequest): string {
  if (state === "open") return "Open, into";
  if (state === "merged") return "Merged into";
  return state === "closed" ? "Closed, was for" : "For";
}

/** Characters of a title that are shown, and how many of those are its end. */
const TITLE = 120;
const TITLE_END = 36;

/** A title that would take up the whole drawer keeps its beginning and its end. */
export function shortened(title: string): string {
  if (title.length <= TITLE) return title;
  const [start] = tailOf(title, title.length - (TITLE - TITLE_END));
  const [, end] = tailOf(title, TITLE_END);
  return `${start}…${end}`;
}

// Times ----------------------------------------------------------------------------

const SECOND = 1_000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;

/** Longer ago than this it says nothing about now. The engine has it as well. */
const OLD = 10 * MINUTE;

const clock = new Intl.DateTimeFormat("en", { timeStyle: "short" });

export function durationOf(ms: number): string {
  if (ms < MINUTE) return `${Math.max(1, Math.round(ms / SECOND))} s`;
  const whole = Math.floor(ms / (ms < HOUR ? SECOND : MINUTE));
  const [large, small] = ms < HOUR ? ["min", "s"] : ["h", "min"];
  const rest = whole % 60;
  return `${Math.floor(whole / 60)} ${large}${rest > 0 ? ` ${rest} ${small}` : ""}`;
}

/** The end of "Read …". */
export function agoWords(then: number, now: number): string {
  const passed = now - then;
  if (passed < MINUTE) return "just now";
  if (passed < HOUR) return `${Math.floor(passed / MINUTE)} min ago`;
  return atWords(then, now);
}

/** "at 2:58 PM", and with the day when that was not today. */
export function atWords(then: number, now: number): string {
  const day = onDay(then, now);
  const at = `at ${clock.format(then)}`;
  return day === "today" ? at : `${day} ${at}`;
}

/** The end of "as of …". */
export const asOf = (then: number, now: number): string =>
  atWords(then, now).replace(/^at /, "");

const isLongAgo = (at: number, now: number): boolean =>
  now - at > OLD || at - now > MINUTE;

const isOld = ({ freshness, checks }: PrRead, now: number): boolean =>
  freshness.is_old ||
  isLongAgo(freshness.read_at, now) ||
  (checks !== null && isLongAgo(checks.read_at, now));

/**
 * Whether what was read can look like the state of things. The engine works that
 * out when it is asked, and time goes on after that.
 */
export const isFresh = (read: PrRead, now: number): boolean =>
  read.freshness.is_current && !isOld(read, now);

/** Nothing else is wrong with it. It is not about what is in the folder. */
export const isOfAnotherCommit = (read: PrRead, now: number): boolean =>
  read.freshness.note !== null &&
  !read.freshness.is_from_before &&
  read.checks_problem === null &&
  !isOld(read, now);

/** After the few words of the button, when it is not known to be so now. */
export function notNow(read: PrRead, now: number): string {
  if (!isOfAnotherCommit(read, now))
    return ` ${atWords(read.freshness.read_at, now)}`;
  return read.freshness.commit === "ahead"
    ? ", earlier commit"
    : ", other commit";
}

const isTime = (it: unknown): boolean =>
  typeof it === "number" && Number.isFinite(it) && it > 0;

/** Without that nobody could tell how old it is, and so it is not shown. */
export const hasTime = ({ freshness, checks }: PrRead): boolean =>
  isTime(freshness?.read_at) && (checks === null || isTime(checks.read_at));

// One check ------------------------------------------------------------------------

/**
 * What became of a check, and how long that took. `at` is when it was looked at:
 * one that ran then has not run on since, as far as anybody knows.
 */
export function resultOf(check: PrCheck, at: number): string {
  const { bucket, started_at, duration_ms } = check;
  const took = duration_ms === null ? "" : durationOf(duration_ms);
  switch (bucket) {
    case "fail":
      return took ? `Failed after ${took}` : "Failed";
    case "cancel":
      return took ? `Canceled after ${took}` : "Canceled";
    case "pass":
      return took ? `Passed in ${took}` : "Passed";
    case "skipping":
      return "Skipped";
    case "pending": {
      if (started_at === null) return "Not done yet";
      // The clocks of the Mac and of GitHub need not agree.
      const ran = at - started_at;
      if (ran < MINUTE) return "Running, just started";
      return `Running for ${durationOf(ran - (ran % MINUTE))}`;
    }
    default:
      return "Unknown";
  }
}

/**
 * The engine has them by what became of them, the worst first. Of those that failed,
 * and of those that run, the ones that hold up the merge come before the others.
 */
export function inOrder(list: readonly PrCheck[]): PrCheck[] {
  const buckets = [...new Set(list.map(({ bucket }) => bucket))];
  return buckets.flatMap((bucket) => {
    const all = list.filter((it) => it.bucket === bucket);
    if (bucket !== "fail" && bucket !== "pending") return all;
    const isFirst = ({ required }: PrCheck) => required === "yes";
    return [...all.filter(isFirst), ...all.filter((it) => !isFirst(it))];
  });
}

/** Nothing when GitHub did not say. */
export const REQUIRED: Readonly<
  Record<PrCheck["required"], string | undefined>
> = {
  yes: "Required",
  no: "Not required",
  unknown: undefined,
};
