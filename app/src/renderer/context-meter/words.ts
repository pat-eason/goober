// How full an agent is, as numbers and words. Nobody has to know what a context
// window is to read this, and an estimate never looks like a count.

import type { ContextParts, ContextReading } from "@goober/protocol";
import { BEHIND, isPlan, providerName } from "../settings/providers.ts";

/** What there is to read, out of what fits. Null when nobody knows that. */
export interface Use {
  tokens: number;
  window: number | null;
}

/** From here on the meter speaks up. The engine decides when that is. */
export const NEARLY_FULL = 80;

/**
 * In whole percent and rounded down, so that it says 80 when the engine finds
 * it nearly full and not a moment before. Undefined without a window.
 */
export function shareOf({ tokens, window }: Use): number | undefined {
  if (window === null || window <= 0) return undefined;
  return Math.min(100, Math.floor((tokens * 100) / window));
}

export type Level = "calm" | "nearly" | "over";

/** Above what fits, the engine sends nothing to the agent any more. */
export function levelOf(
  reading: Pick<ContextReading, "nearly_full"> & Use,
): Level {
  const { tokens, window, nearly_full } = reading;
  if (window !== null && tokens > window) return "over";
  return nearly_full ? "nearly" : "calm";
}

const whole = new Intl.NumberFormat("en");
const about = new Intl.NumberFormat("en", { maximumSignificantDigits: 2 });
const short = new Intl.NumberFormat("en", { notation: "compact" });

export const number = (tokens: number): string => whole.format(tokens);

/** Beside the name of the agent, where there is little room. */
export function glance(use: Use): string {
  const share = shareOf(use);
  if (share === undefined) return `${short.format(use.tokens)} tokens`;
  return share === 0 ? "<1%" : `${share}%`;
}

const part = (share: number) => (share === 0 ? "less than 1%" : `${share}%`);

/** How full it is, in a few words, after the name. */
export function fullness(reading: ContextReading): string {
  const { basis, tokens } = reading;
  const share = shareOf(reading);
  if (share === undefined)
    return basis === "counted"
      ? `${number(tokens)} tokens to read`
      : `about ${about.format(tokens)} tokens to read`;
  if (levelOf(reading) === "over") return "more to read than it can";
  return `${part(share)} of what it can read`;
}

/** What comes after the number on the button, for who does not see the bar. */
export function spoken(reading: ContextReading): string {
  const level = levelOf(reading);
  const rest =
    shareOf(reading) === undefined ? " to read" : " of what it can read";
  const word = { calm: "", nearly: ", nearly full", over: ", too full" }[level];
  return `${rest}${word}. Show details`;
}

/** In the order in which an agent reads them. */
export const PARTS: readonly { part: keyof ContextParts; label: string }[] = [
  { part: "instructions", label: "Instructions and persona" },
  { part: "profile", label: "About you" },
  { part: "conversation", label: "The conversation" },
  { part: "threads", label: "What came back from threads" },
  // Also without a task: agents are told how to suggest them.
  { part: "plan", label: "Tasks, and how to suggest them" },
];

/** The last row. The rows above it add up to this, to the last digit. */
export const total = ({ tokens, window, basis }: ContextReading) => ({
  label: basis === "counted" ? "In all, counted" : "In all, estimated",
  value:
    window === null ? number(tokens) : `${number(tokens)} of ${number(window)}`,
});

const time = new Intl.DateTimeFormat("en", { timeStyle: "short" });
const date = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "short",
});

const when = (then: number, now: number): string =>
  new Date(then).toDateString() === new Date(now).toDateString()
    ? `at ${time.format(then)}`
    : `on ${date.format(then)}`;

/** Who came up with the number, and from what. */
export function source(
  name: string,
  { provider, basis, count, last_reply: last }: ContextReading,
  now: number,
): string {
  const who = providerName(isPlan(provider) ? BEHIND[provider] : provider);
  if (basis === "counted" && count)
    return `${who} counted this for ${name}'s last reply, ${when(count.at, now)}. How it splits up is Goober's estimate.`;
  if (!last)
    return `This is Goober's estimate, because ${name} hasn't replied here yet.`;
  if (count) {
    // It can have had another model in between.
    const reply = count.at === last.at ? `${name}'s last reply` : "a reply";
    return `This is Goober's estimate. It starts from what ${who} counted for ${reply}, ${when(count.at, now)}, and adds what is new since.`;
  }
  if (!last.counted)
    return `This is Goober's estimate. No count was reported for ${name}'s last reply.`;
  return `This is Goober's estimate, because ${name} or what it reads has changed since its last reply. ${who} counts it again with the next one.`;
}
