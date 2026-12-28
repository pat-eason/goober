// What pays for the next reply on a plan, as far as anybody knows: the plan, usage
// credits after a yes of the user's, or nothing until the plan has usage again.

import type { ClaudePlanUsedUp, Question } from "@goober/protocol";
import { useEffect, useState } from "react";
import type { PlanId } from "../settings/providers.ts";
import { useAskAgain, useUsedUp } from "./data/used-up.ts";

/** Held back for one of these, the plan has nothing left. */
const NOTHING_LEFT = ["plan_used_up", "plan_usage_credits"];

/** Whether a time has come. It looks again at that time. */
export function useIsOver(at: number | null): boolean {
  const [now, setNow] = useState(Date.now);
  const left = at === null ? 0 : at - now;
  useEffect(() => {
    if (left <= 0) return;
    // A plan can take days, and a timer that is too long ends at once.
    const wait = Math.min(left, 3_600_000);
    const timer = setTimeout(() => setNow(Date.now()), wait);
    return () => clearTimeout(timer);
  }, [left]);
  return at !== null && left <= 0;
}

export type PlanUse =
  | { by: "plan" | "credits" }
  /** Null when nobody has said until when. */
  | { by: "nobody"; until: number | null };

/** What holds back an agent on that plan. */
type Holds = Pick<Question, "code" | "plan">;

/**
 * Undefined as long as nobody knows. `told` is what the engine says about the
 * session, which it can only do for the Claude plan.
 */
export function planUse(
  plan: PlanId,
  question: Holds | undefined,
  told: ClaudePlanUsedUp | undefined,
  now = Date.now(),
): PlanUse | undefined {
  // It says no time and can't be asked, so what it refused was only that reply. The
  // question above the field says that, and there is nothing to add to it.
  if (plan === "chatgpt") return { by: "plan" };
  if (question && NOTHING_LEFT.includes(question.code)) {
    const until = question.plan?.resets_at ?? null;
    // The question stays when that time has come, and the plan has usage again.
    if (until === null || until > now) return { by: "nobody", until };
  }
  if (told === undefined) return undefined;
  const { used_up } = told;
  if (used_up === null) return { by: "plan" };
  return used_up.credits === "allowed"
    ? { by: "credits" }
    : { by: "nobody", until: used_up.resets_at };
}

/** The same in a session, or in one that has yet to begin. */
export function usePlanUse(
  plan: PlanId,
  session = "",
  question?: Holds,
): PlanUse | undefined {
  const asks = plan === "claude_plan" ? session : undefined;
  const told = useUsedUp(asks);
  const next = told?.yes_until ?? told?.used_up?.resets_at ?? null;
  useAskAgain(asks, useIsOver(next));
  // The question has a time of its own.
  useIsOver(question?.plan?.resets_at ?? null);
  return planUse(plan, question, told);
}
