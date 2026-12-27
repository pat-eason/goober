// What a session says when an agent on a plan is held back: what has happened, what
// has to come first, and what a yes does. A plan has no amounts. What is counted is
// what is sent to it.

import type { PlanTrouble, Question } from "@goober/protocol";
import { useEffect, useState } from "react";
import { explainCode } from "../nav/data/problems.ts";
import { here, placeOf } from "../nav/places.ts";
import { usePlanIsBack } from "../providers/place-facts.ts";
import { upper, usedUpWords, WAY_WORDS } from "../providers/place-words.ts";
import type { MakerWay } from "../providers/places.ts";
import {
  isPlan,
  type PlanId,
  providerName,
  yourPlan,
} from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";
import { nameOf, PLAN_TOOLS } from "../tools/names.ts";
import { counted } from "../workspaces/words.ts";

/** Somewhere in the app, or the page of whoever makes the tool. */
export type WayOut = { href: string; label: string } | { maker: MakerWay };

export interface Asked {
  title: string;
  text: string;
  /** On the button that tries again. */
  yes: string;
  /** Where the reason can be dealt with. It comes before the yes. */
  link?: WayOut;
  /** Another way out, for somebody who doesn't want to say yes. */
  other?: WayOut;
}

/** The agent that is held back. */
export interface Held {
  id: string;
  name: string;
  provider: string;
}

const TOOL = nameOf(PLAN_TOOLS.claude_plan);

/** What has to come first: at the plan's own row, at the maker's, or here. */
type First = { row: string } | { maker: MakerWay } | "model" | undefined;
type Trouble = readonly [title: (name: string) => string, first: First];

const UPDATE: First = { maker: "update" };
const INSTALL: First = { maker: "install" };
const SIGN_IN: First = { row: WAY_WORDS.change_sign_in };
const OPEN: First = { row: "Open Models and keys" };

/** Goober asks for these before it sends anything, so it can see them go away. */
const BEFORE = {
  plan_off: [(name) => `${name} can't use that plan now.`, OPEN],
  plan_tool_missing: [
    (name) => `${name} needs ${TOOL} to answer.`,
    { maker: "get" },
  ],
  plan_tool_too_old: [(name) => `${name} needs a newer ${TOOL}.`, UPDATE],
  plan_tool_not_original: [() => `Goober doesn't start this ${TOOL}.`, INSTALL],
  plan_tool_not_safe: [() => `Goober doesn't start this ${TOOL}.`, INSTALL],
  plan_tool_silent: [() => `${TOOL} doesn't answer.`, undefined],
  plan_signed_out: [
    (name) => `${name} can't answer until you sign in.`,
    { row: WAY_WORDS.sign_in },
  ],
  plan_other_sign_in: [
    (name) => `${name} can't answer until you sign in with your plan.`,
    SIGN_IN,
  ],
  chatgpt_off: [(name) => `${name} can't use that plan now.`, OPEN],
  chatgpt_signed_out: [
    (name) => `${name} can't answer until you sign in.`,
    { row: WAY_WORDS.continue },
  ],
} as const satisfies Record<string, Trouble>;

/** These show only once the tool has begun. What it says before is no proof. */
const AFTER = {
  plan_pays_by_key: [
    (name) => `A key would have paid for ${name}, and not your plan.`,
    SIGN_IN,
  ],
  plan_paid_by_key: [() => "A key may have paid for the last reply.", SIGN_IN],
  plan_tool_not_clean: [(name) => `${name} can't use this ${TOOL}.`, UPDATE],
  plan_tool_not_allowed: [
    (name) => `Your organization's settings stop ${name} here.`,
    "model",
  ],
  plan_tool_unfit: [(name) => `${name} can't use this ${TOOL}.`, UPDATE],
} as const satisfies Record<string, Trouble>;

const TROUBLES: Readonly<
  Record<Exclude<PlanTrouble, "plan_usage_credits">, Trouble>
> &
  Readonly<Record<string, Trouble | undefined>> = { ...BEFORE, ...AFTER };

/** Of a question about a plan, whatever it is that is asked. */
export const isAboutPlan = ({ code, plan }: Question): boolean =>
  plan !== null || Object.hasOwn(TROUBLES, code);

const requests = (count: number) => counted(count, "request", "requests");

/** Whether a time has come. It looks again at that time. */
function useIsOver(at: number | null): boolean {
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

/** What has changed since then, as far as the app can see it. */
export interface Since {
  /** The plan can be used again, for one of those that are seen before. */
  isBack: boolean;
  /** The plan has usage again, by the time that came with the question. */
  isRenewed: boolean;
}

export function useSince(
  question: Question | undefined,
  provider: string | undefined,
): Since {
  const { code = "", plan } = question ?? {};
  const isSeen = provider !== undefined && isPlan(provider) && code in BEFORE;
  const isBack = usePlanIsBack(isSeen ? provider : undefined);
  const isRenewed = useIsOver(
    code === "plan_used_up" ? (plan?.resets_at ?? null) : null,
  );
  return { isBack, isRenewed };
}

function wayOut(first: First, { id, provider }: Held): WayOut | undefined {
  if (first === undefined) return undefined;
  if (first === "model")
    return {
      href: placeOf.agentModel(id, here()),
      label: "Choose another model",
    };
  if ("maker" in first) return first;
  const plan: PlanId = isPlan(provider) ? provider : "claude_plan";
  return { href: placeOf.aPlan(plan, here()), label: first.row };
}

/** `held` is undefined for an agent that isn't there any more. */
export function askAboutPlan(
  { code, plan }: Question,
  held: Held | undefined,
  { isBack, isRenewed }: Since,
): Asked {
  const name = held?.name ?? "An agent";
  const again = "Try again";
  if (held && !isPlan(held.provider))
    return {
      title: `${name} answers with another model now.`,
      text: `It comes from ${providerName(held.provider)} and not from that plan. Try again, and the answer comes.`,
      yes: again,
    };
  const whose =
    held && isPlan(held.provider) ? yourPlan(held.provider) : "your plan";
  const other = held && wayOut("model", held);
  const limit = plan?.limit ?? null;
  const used = plan?.used ?? 0;
  const resetsAt = plan?.resets_at ?? null;
  switch (code) {
    case "plan_ask_to_continue":
      return {
        title: `Continue? Up to ${counted(plan?.more ?? 1, "more request", "more requests")} to your plan.`,
        text: `Your message has taken ${requests(used)} so far. A reply is one, and each time an agent looks at files for it is one more.`,
        yes: "Continue",
      };
    case "plan_daily_stop":
      return {
        title: `Your limit for today stops ${name} here.`,
        text: `Your plans have had ${limit === null ? requests(used) : `${used.toLocaleString("en")} of ${requests(limit)}`} today. Nothing is sent until you raise the limit or the next day begins.`,
        yes: again,
        link: { href: addressOf("settings", "limits"), label: "Open limits" },
      };
    case "plan_used_up": {
      if (isRenewed)
        return {
          title: `${upper(whose)} has usage again.`,
          text: `Try again, and ${name} answers.`,
          yes: again,
        };
      return {
        title: `${upper(whose)} is ${usedUpWords(resetsAt)}.`,
        text: `${resetsAt === null ? "Nobody has said when it has usage again. " : ""}You can wait, or give ${name} another model. Nothing is sent anywhere else by itself.`,
        yes: again,
        ...(other && { link: other }),
      };
    }
    case "plan_usage_credits":
      return {
        title: "Continue with usage credits? They cost money.",
        text: `${upper(whose)} is ${usedUpWords(resetsAt)}. A yes lets every agent on it use the usage credits of your account until it has usage again.`,
        yes: "Use credits",
        ...(other && { other }),
      };
  }
  if (isBack)
    return {
      title: `${name} can answer now.`,
      text: `${upper(whose)} is there again. Try again, and the answer comes.`,
      yes: again,
    };
  const [title, first] = TROUBLES[code] ?? [
    () => `${name} can't be asked right now.`,
    undefined,
  ];
  const link = held && wayOut(first, held);
  return {
    title: title(name),
    text: explainCode(code),
    yes: again,
    ...(link && { link }),
  };
}
