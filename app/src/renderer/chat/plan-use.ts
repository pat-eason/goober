// What pays for the next reply on a plan, as far as anybody here knows: the plan,
// usage credits after a yes of the user's, or nothing until the plan has usage again.
//
// The engine has one answer for a plan, and a yes to credits is for one session. It
// is given in the app and nowhere else, so the app remembers where. When the engine
// may have ended since, nobody knows of a yes any more, and it isn't claimed.

import type { ClaudePlanState, Message, Question } from "@goober/protocol";
import { useEffect, useState, useSyncExternalStore } from "react";
import { listen } from "../nav/data/workspace.ts";
import {
  useClaudePlan,
  useClaudePlanLook,
  useIsSeen,
} from "../providers/claude-plan.ts";
import type { PlanId } from "../settings/providers.ts";

/** Held back for one of these, the plan has nothing left. */
export const isNothingLeft = (code: string): boolean =>
  code === "plan_used_up" || code === "plan_usage_credits";

/** The longest that a yes to usage credits is good for. */
export const LONGEST_YES = 24 * 3_600_000;

/** Until when, by session with all of its threads. */
let agreed: ReadonlyMap<string, number> = new Map();
const watchers = new Set<() => void>();
const watch = (changed: () => void): (() => void) => {
  watchers.add(changed);
  return () => watchers.delete(changed);
};
function set(next: ReadonlyMap<string, number>): void {
  agreed = next;
  for (const watcher of [...watchers]) watcher();
}

/** The user has said yes there. `resetsAt` is what the question said. */
export function agree(
  session: string,
  resetsAt: number | null,
  now = Date.now(),
): void {
  const longest = now + LONGEST_YES;
  const until =
    resetsAt !== null && resetsAt > now ? Math.min(resetsAt, longest) : longest;
  set(new Map([...agreed, [session, until]]));
}

/** The engine asks there once more, or would, so an earlier yes is over. */
export function askedAgain(session: string): void {
  if (agreed.has(session))
    set(new Map([...agreed].filter(([each]) => each !== session)));
}

/** Until when the user has said yes there. */
export const agreedUntil = (session: string): number | undefined =>
  agreed.get(session);

listen((message) => {
  // The engine forgets a yes with everything else that was said there.
  if (message.push === "event" && message.kind === "session.purged")
    askedAgain(message.entity_id);
  if (message.push !== "subscribed" && message.push !== "resync_required")
    return;
  if (agreed.size > 0) set(new Map());
});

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

/** What a session shows of a plan. */
export interface Signs {
  /** What holds back an agent on that plan. */
  question?: Pick<Question, "code" | "plan"> | undefined;
  /** The last reply from an agent on that plan that has ended. */
  last?: Pick<Message, "created_at" | "end" | "cost"> | undefined;
}

/** What is known without the session. */
interface Known {
  /** Until when the user has said yes to usage credits there. */
  yes?: number | undefined;
  /** What the plan said last, and when it was asked. Only one of them can be. */
  found?: ClaudePlanState | undefined;
  at?: number;
}

/**
 * `isDoubtful` is whether to ask the plan: a reply ended as if there was nothing
 * left, or that was so the last time.
 */
export function planUse(
  plan: PlanId,
  { question, last, yes, found, at = 0 }: Signs & Known,
  now = Date.now(),
): PlanUse & { isDoubtful: boolean } {
  const isOver = (time: number | null) => time !== null && time <= now;
  if (question && isNothingLeft(question.code))
    return {
      by: "nobody",
      until: question.plan?.resets_at ?? null,
      isDoubtful: false,
    };
  // It says no time and can't be asked, so what it refused was only that reply.
  if (plan === "chatgpt") return { by: "plan", isDoubtful: false };
  if (yes !== undefined && yes > now)
    return { by: "credits", isDoubtful: false };
  const used = found?.used_up ?? null;
  const isUsedUp = used !== null && !isOver(used.resets_at);
  const end = last?.end?.code === "plan_used_up" ? last.end : undefined;
  const refusal = end && !isOver(end.retry_at) ? end : undefined;
  const isDoubtful =
    isUsedUp || refusal !== undefined || last?.cost?.basis === "unknown";
  const isNews = found !== undefined && at > (last?.created_at ?? 0);
  // The plan has paid for a reply since it was asked, so it has something left.
  const isBack = !isNews && last?.cost?.basis === "plan" && !refusal;
  if (isUsedUp && !isBack)
    return { by: "nobody", until: used.resets_at, isDoubtful };
  if (refusal && !isNews)
    return { by: "nobody", until: refusal.retry_at, isDoubtful };
  return { by: "plan", isDoubtful };
}

/** The same in a session. Asking the plan starts a program, so it is rarely asked. */
export function usePlanUse(
  plan: PlanId,
  session = "",
  { question, last }: Signs = {},
): PlanUse {
  const yes = useSyncExternalStore(watch, () => agreedUntil(session));
  const { found, at } = useClaudePlanLook();
  const known = {
    yes,
    at,
    found: typeof found === "object" ? found : undefined,
  };
  const { isDoubtful, ...use } = planUse(plan, { question, last, ...known });
  useClaudePlan(useIsSeen() && isDoubtful, last?.created_at);
  // It is another one at that time.
  useIsOver(use.by === "nobody" ? use.until : (yes ?? null));
  return use;
}
