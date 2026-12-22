// Amounts are typed in dollars and kept in whole millionths of a dollar. Both
// ways go over the digits, never over a decimal number: 0.1 has no exact one,
// and what is shown has to be what is stored.

import { CHAT_LIMITS } from "@goober/protocol";

const DECIMALS = 6;

/** What is typed, in millionths. Undefined when it is not an amount. */
export function parseDollars(text: string): number | undefined {
  const parts = /^\$?\s*(\d{0,7})(?:\.(\d{0,6}))?$/.exec(text.trim());
  const [, dollars = "", fraction = ""] = parts ?? [];
  if (dollars === "" && fraction === "") return undefined;
  // At most 13 digits, so this is exact.
  const micro = Number(dollars + fraction.padEnd(DECIMALS, "0"));
  return micro <= CHAT_LIMITS.microUsd ? micro : undefined;
}

/** `2500000` is "2.50". More decimals only where they say something. */
export function formatDollars(micro: number): string {
  const digits = String(micro).padStart(DECIMALS + 1, "0");
  const dollars = digits.slice(0, -DECIMALS);
  const fraction = digits.slice(-DECIMALS).replace(/0{1,4}$/, "");
  return `${dollars}.${fraction}`;
}

const CENT = 10_000;
/** Nobody needs more than four places. */
const LEAST = 100;

/**
 * An amount at a glance: the first two digits that count, in no more than four
 * places, and from a dollar on every cent. It is rounded up, so nothing ever
 * costs more than it says: "$0.011" for a little less. Wherever this is shown,
 * the exact amount has to be there as well for whoever asks: see `Amount` in
 * chat/cost.tsx.
 */
export function roundDollars(micro: number): string {
  let step = LEAST;
  while (step < CENT && step * 100 <= micro) step *= 10;
  return `$${formatDollars(Math.ceil(micro / step) * step)}`;
}

/** The same for what was spent, where no "at most" stands beside it. */
export const spentDollars = (micro: number): string =>
  micro > 0 && micro < LEAST
    ? `less than ${roundDollars(LEAST)}`
    : roundDollars(micro);

/** An amount as it is, for reading: "$10", "$2.50", "$0.010882". */
export const showDollars = (micro: number): string =>
  `$${formatDollars(micro).replace(/\.00$/, "")}`;
