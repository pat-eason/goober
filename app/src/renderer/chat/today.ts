// What of today is worth a look in the status bar, and how requests are said.

import type { UsageToday } from "@goober/protocol";
import { areChosen, type Limits, type Unit } from "../nav/data/limits.ts";
import type { Facts } from "../providers/places.ts";
import { inFull } from "../settings/limit-units.ts";
import {
  formatDollars,
  roundDollars,
  spentDollars,
} from "../settings/money.ts";
import { PLANS } from "../settings/providers.ts";

/**
 * Requests to a plan, what the engine spent, or both. Somebody with only a plan
 * sees no dollars, and somebody with neither has nothing to look at yet.
 */
export function unitsToday(
  today: UsageToday,
  limits: Limits | undefined,
  facts: Facts,
): Unit[] {
  const { spent_micro_usd, reserved_micro_usd, unpriced } = today;
  const isCounted =
    today.plan_requests > 0 || PLANS.some((plan) => facts[plan].chosen);
  const isPaid =
    spent_micro_usd + reserved_micro_usd + unpriced > 0 ||
    facts.keys.chosen ||
    facts.litellm.chosen ||
    // The key is gone, or it is still to come.
    (!isCounted && areChosen(limits, ["dollars"]));
  const units = { requests: isCounted, dollars: isPaid };
  return (["requests", "dollars"] as const).filter((unit) => units[unit]);
}

/** With "and more" or "up to" beside it, it is no less than it says. */
export const soFar = (
  micro: number,
  unpriced: number,
  isMost = false,
): string =>
  unpriced > 0
    ? `${roundDollars(micro)} and more`
    : isMost
      ? roundDollars(micro)
      : spentDollars(micro);

/** For whoever has only a plan and used credits, or stopped a reply at once. */
export const COST_UNKNOWN = "cost unknown";

/** "$1.20 and more of $10.00". */
export const sayDollars = (
  spent: number,
  unpriced: number,
  most: number | undefined,
): string =>
  most !== undefined
    ? // With its cents, as the amount before it has them.
      `${soFar(spent, unpriced)} of $${formatDollars(most)}`
    : spent === 0 && unpriced > 0
      ? COST_UNKNOWN
      : soFar(spent, unpriced);

/** "3 of 300 requests". */
export const sayRequests = (used: number, most: number | undefined): string =>
  most === undefined
    ? `${inFull(used)} ${used === 1 ? "request" : "requests"}`
    : `${inFull(used)} of ${inFull(most)} ${most === 1 ? "request" : "requests"}`;
