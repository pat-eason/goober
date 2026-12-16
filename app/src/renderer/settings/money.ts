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

/** A sum at a glance: "$0.62". It never says nothing for something. */
export function roundDollars(micro: number): string {
  if (micro > 0 && micro < CENT) return "under $0.01";
  return `$${formatDollars(Math.round(micro / CENT) * CENT)}`;
}

/** The same for reading: "$10", "$2.50". */
export const showDollars = (micro: number): string =>
  `$${formatDollars(micro).replace(/\.00$/, "")}`;
