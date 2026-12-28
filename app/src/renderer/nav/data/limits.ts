// The user's limits. What a key or a proxy answers costs money, and what a plan
// answers is counted. Each of the two has a pair of its own, and only the pair
// that an agent needs has to be chosen before it is asked.

import type {
  PlanLimit,
  PlanLimits,
  SetLimits,
  SetPlanLimits,
  SpendLimit,
  SpendLimits,
  UsageToday,
} from "@goober/protocol";
import { isPlan } from "../../settings/providers.ts";
import { call } from "../../shell/engine.ts";

/** Both pairs. Those in dollars came first, and have no name of their own. */
export type Limits = SpendLimits & { plan: PlanLimits };
export type ChangeLimits = SetLimits & { plan?: SetPlanLimits };

export async function askForLimits(): Promise<Limits> {
  const [dollars, plan] = await Promise.all([
    call("limits.get", {}),
    call("limits.get_plan", {}),
  ]);
  return { ...dollars, plan };
}

export async function storeLimits({
  plan,
  ...dollars
}: ChangeLimits): Promise<void> {
  if (Object.keys(dollars).length > 0) await call("limits.set", dollars);
  if (plan !== undefined) await call("limits.set_plan", plan);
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

/** What counts toward the limit of a day. */
export const usedToday = (today: UsageToday, unit: Unit): number =>
  unit === "dollars" ? today.spent_micro_usd : today.plan_requests;
