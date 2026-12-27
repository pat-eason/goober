// The user's limits. What a key or a proxy answers costs money, and what a plan
// answers is counted. Each of the two has a pair of its own, and only the pair
// that an agent needs has to be chosen before it is asked.

import type {
  SetLimits,
  SpendLimit,
  SpendLimits,
  UsageToday,
} from "@goober/protocol";
import type { KnownMethod } from "../../../preload/calls.ts";
import { isPlan } from "../../settings/providers.ts";
import { call } from "../../shell/engine.ts";
import { hasCode } from "./problems.ts";

/** So many requests, or none. A reply is one, and each look at a file is one. */
export type PlanLimit = "off" | { requests: number };

/** Null is one that was never chosen, as with those in dollars. */
export interface PlanLimits {
  /** Once so many have gone out for one message, the next one asks first. */
  burst_ask: PlanLimit | null;
  /** No more of them on one day. */
  daily_stop: PlanLimit | null;
}

/** Both pairs. Those in dollars came first, and have no name of their own. */
export type Limits = SpendLimits & { plan: PlanLimits };
export type ChangeLimits = SetLimits & { plan?: Partial<PlanLimits> };

const GET_PLAN = "limits.get_plan" as KnownMethod;
const SET_PLAN = "limits.set_plan" as KnownMethod;
const NEVER: PlanLimits = { burst_ask: null, daily_stop: null };

export async function askForLimits(): Promise<Limits> {
  const [dollars, plan] = await Promise.all([
    call("limits.get", {}),
    call(GET_PLAN, {}).catch((error) => {
      // An engine that knows no plans yet.
      if (!hasCode(error, "bad_request")) throw error;
      return NEVER;
    }),
  ]);
  return { ...dollars, plan: plan as unknown as PlanLimits };
}

export async function storeLimits({
  plan,
  ...dollars
}: ChangeLimits): Promise<void> {
  if (Object.keys(dollars).length > 0) await call("limits.set", dollars);
  if (plan !== undefined) await call(SET_PLAN, plan as never);
}

export type Unit = "dollars" | "requests";

/** What a reply of an agent with this provider is counted in. */
export const unitOf = (provider: string): Unit =>
  isPlan(provider) ? "requests" : "dollars";

/** Those of plans first, as everywhere. */
export const unitsOf = (providers: Iterable<string>): Unit[] => {
  const units = new Set([...providers].map(unitOf));
  return (["requests", "dollars"] as const).filter((unit) => units.has(unit));
};

/** The two of a pair: what asks first, and what ends the day. */
export function pairOf(
  limits: Limits,
  unit: Unit,
): [asks: SpendLimit | PlanLimit | null, stops: SpendLimit | PlanLimit | null] {
  const { burst_ask, daily_stop } = unit === "dollars" ? limits : limits.plan;
  return [burst_ask, daily_stop];
}

/** Whether both of each pair are chosen. Off is a choice. */
export const areChosen = (
  limits: Limits | undefined,
  units: readonly Unit[],
): boolean =>
  limits !== undefined &&
  units.every((unit) => !pairOf(limits, unit).includes(null));

/** Nothing of these pairs was ever chosen. */
export const isUntouched = (limits: Limits, units: readonly Unit[]): boolean =>
  units.every((unit) => pairOf(limits, unit).every((it) => it === null));

/** Requests to plans, which are in none of the amounts. */
export const planRequests = (used: object): number =>
  (used as { plan_requests?: number }).plan_requests ?? 0;

/** What counts toward the limit of a day. */
export const usedToday = (today: UsageToday, unit: Unit): number =>
  unit === "dollars" ? today.spent_micro_usd : planRequests(today);
