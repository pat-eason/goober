// What a session says when an agent on a plan is held back: what has happened, what
// has to come first, and what a yes does. A plan has no amounts. What is counted is
// what is sent to it.

import type { ChatGptTrouble, PlanTrouble, Question } from "@goober/protocol";
import { explainCode } from "../nav/data/problems.ts";
import { here, placeOf } from "../nav/places.ts";
import { useIsOnlyPlace, usePlanIsBack } from "../providers/place-facts.ts";
import {
  creditsCost,
  isUsedUpWords,
  upper,
  usedUpWords,
  WAY_WORDS,
} from "../providers/place-words.ts";
import type { MakerWay } from "../providers/places.ts";
import {
  COMPANIES,
  isPlan,
  type PlanId,
  providerName,
  yourPlan,
} from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";
import { nameOf, PLAN_NAMES, PLAN_TOOLS } from "../tools/names.ts";
import { counted } from "../workspaces/words.ts";
import { useIsOver } from "./plan-use.ts";

/** The longest that a yes to usage credits is good for. */
const LONGEST_YES = 24 * 3_600_000;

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
  /** What the agent waits for, where nothing is missing that comes by itself. */
  waits?: string;
  /** For the answer with what the agent has read so far, with what it costs. */
  now?: string;
}

/** The agent that is held back. */
export interface Held {
  id: string;
  name: string;
  provider: string;
}

const TOOL = nameOf(PLAN_TOOLS.claude_plan);
const CHATGPT = PLAN_NAMES.chatgpt;
const OPENAI = COMPANIES.openai;

/** What has to come first: at the plan's own row, at the maker's, or here. */
type First = { row: string } | { maker: MakerWay } | "model" | undefined;
/**
 * The text has room for one line beside the buttons. All of it is said where the
 * plan is, and at the end of a reply. `alone` is the text for somebody who has no
 * other place with models.
 */
type Trouble = readonly [
  title: (name: string) => string,
  text: string,
  first: First,
  alone?: string,
];

const UPDATE: First = { maker: "update" };
const INSTALL: First = { maker: "install" };
const SIGN_IN: First = { row: WAY_WORDS.change_sign_in };
const OPEN: First = { row: "Open Models and keys" };

/** Goober asks for these before it sends anything, so it can see them go away. */
const BEFORE = {
  plan_off: [
    (name) => `${name} can't use that plan now.`,
    "Use it again in Models and keys.",
    OPEN,
  ],
  plan_tool_missing: [
    (name) => `${name} needs ${TOOL} to answer.`,
    "It isn't on this Mac. Install it and try again.",
    { maker: "get" },
  ],
  plan_tool_too_old: [
    (name) => `${name} needs a newer ${TOOL}.`,
    "Update it and try again.",
    UPDATE,
  ],
  plan_tool_not_original: [
    () => `Goober doesn't start this ${TOOL}.`,
    `It isn't signed by ${COMPANIES.anthropic}. Install the original.`,
    INSTALL,
  ],
  plan_tool_not_safe: [
    () => `Goober doesn't start this ${TOOL}.`,
    "Others can change it. Install it where only you can.",
    INSTALL,
  ],
  plan_tool_silent: [
    () => `${TOOL} doesn't answer.`,
    "Nothing was sent. Try again in a moment.",
    undefined,
  ],
  plan_signed_out: [
    (name) => `${name} can't answer until you sign in.`,
    // It can also have been refused only once it was used.
    `${TOOL} isn't signed in now.`,
    { row: WAY_WORDS.sign_in },
  ],
  plan_other_sign_in: [
    (name) => `${name} can't answer until you sign in with your plan.`,
    `${TOOL} is signed in another way now.`,
    SIGN_IN,
  ],
  chatgpt_off: [
    (name) => `${name} can't use that plan now.`,
    "Use it again in Models and keys.",
    OPEN,
  ],
  chatgpt_signed_out: [
    (name) => `${name} can't answer until you sign in.`,
    `Goober isn't signed in with ${CHATGPT} now.`,
    { row: WAY_WORDS.continue },
  ],
  chatgpt_sign_in_again: [
    (name) => `${name} can't answer until you sign in again.`,
    `Your sign-in with ${CHATGPT} is over.`,
    { row: WAY_WORDS.continue },
  ],
} as const satisfies Record<string, Trouble>;

/**
 * Nothing that the app can see says when these are over: a tool shows them only once
 * it has begun, and OpenAI once it was asked.
 */
const AFTER = {
  plan_pays_by_key: [
    (name) => `A key would have paid for ${name}, and not your plan.`,
    "Nothing was read. Sign in with your plan and try again.",
    SIGN_IN,
  ],
  plan_paid_by_key: [
    () => "A key may have paid for the last reply.",
    "Goober stopped it. Sign in with your plan and try again.",
    SIGN_IN,
  ],
  plan_tool_not_clean: [
    (name) => `${name} can't use this ${TOOL}.`,
    "It brought tools of its own. Update it and try again.",
    UPDATE,
  ],
  plan_tool_not_allowed: [
    (name) => `Your organization's settings stop ${name} here.`,
    "Ask whoever looks after them, or get models elsewhere.",
    "model",
  ],
  plan_tool_unfit: [
    (name) => `${name} can't use this ${TOOL}.`,
    "It doesn't take what Goober says. Update it and try again.",
    UPDATE,
  ],
  plan_call_unreadable: [
    (name) => `${name} asked for something in a garbled way.`,
    "That can happen once in a while. Try again.",
    undefined,
  ],
  chatgpt_unreachable: [
    () => `Goober couldn't reach ${OPENAI}.`,
    "You are still signed in. Check your internet connection.",
    undefined,
  ],
  chatgpt_keychain: [
    () => "The Mac Keychain didn't let Goober use your sign-in.",
    "Unlock it, or allow Goober when macOS asks.",
    undefined,
  ],
  chatgpt_setting_unread: [
    () => "Goober couldn't read its own settings.",
    "You are still signed in. Restart Goober if that stays.",
    undefined,
  ],
  chatgpt_usage_unknown: [
    () => `${OPENAI} can't check your ${CHATGPT} plan right now.`,
    "Nothing is wrong with your sign-in. Try again in a moment.",
    undefined,
  ],
  chatgpt_not_eligible: [
    () => `${OPENAI} doesn't let this ${CHATGPT} account answer in other apps.`,
    "Sign in with another account, or choose another model.",
    "model",
    "Sign in with another account, or add other models.",
  ],
  chatgpt_not_allowed: [
    () => `${OPENAI} doesn't let Goober use your ${CHATGPT} plan for this.`,
    "Sign out and in again once, or choose another model.",
    "model",
    "Sign out and in again once, or add other models.",
  ],
  chatgpt_unsupported: [
    (name) => `${OPENAI} didn't take what ${name} sent.`,
    "A newer Goober may help. Until then choose another model.",
    "model",
    "A newer Goober may help. Until then add other models.",
  ],
  chatgpt_unavailable: [
    (name) => `${OPENAI} turned ${name} away. Goober doesn't know why.`,
    "Try again later, or choose another model.",
    "model",
    "Try again later, or add other models.",
  ],
} as const satisfies Record<string, Trouble>;

/** Those that hold somebody back. A reply can end with one of two more. */
type Holding =
  | Exclude<PlanTrouble, "plan_usage_credits">
  | Exclude<ChatGptTrouble, "chatgpt_failed" | "chatgpt_incomplete">;

const TROUBLES: Readonly<Record<Holding, Trouble>> &
  Readonly<Record<string, Trouble | undefined>> = { ...BEFORE, ...AFTER };

/** Another model is a way out of these. */
const isElsewhere = (code: string): boolean =>
  ["plan_used_up", "plan_usage_credits"].includes(code) ||
  TROUBLES[code]?.[2] === "model";

/** Of a question about a plan, whatever it is that is asked. */
export const isAboutPlan = ({ code, plan }: Question): boolean =>
  plan !== null || Object.hasOwn(TROUBLES, code);

const requests = (count: number) => counted(count, "request", "requests");

/** What has changed since then, as far as the app can see it. */
export interface Since {
  /** The plan can be used again, for one of those that are seen before. */
  isBack: boolean;
  /** The plan has usage again, by the time that came with the question. */
  isRenewed: boolean;
  /** The user has no other place with models, so a list of them is no way out. */
  isOnly: boolean;
}

export function useSince(
  question: Question | undefined,
  provider: string | undefined,
): Since {
  const { code = "", plan } = question ?? {};
  const held =
    provider !== undefined && isPlan(provider) ? provider : undefined;
  const isBack = usePlanIsBack(code in BEFORE ? held : undefined);
  const isOnly = useIsOnlyPlace(isElsewhere(code) ? held : undefined);
  const isRenewed = useIsOver(
    code === "plan_used_up" ? (plan?.resets_at ?? null) : null,
  );
  return { isBack, isRenewed, isOnly };
}

function wayOut(
  wanted: First,
  { id, provider }: Held,
  isOnly: boolean,
): WayOut | undefined {
  const first = wanted === "model" && isOnly ? OPEN : wanted;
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

/**
 * The same way out at the end of a reply that broke off for one of these reasons.
 * Undefined for any other, and for an agent that isn't on a plan any more.
 */
export function usePlanWay(
  code: string | undefined,
  held: Held | undefined,
): WayOut | undefined {
  const first = code === undefined ? undefined : TROUBLES[code]?.[2];
  const plan = held && isPlan(held.provider) ? held.provider : undefined;
  const isOnly = useIsOnlyPlace(first === "model" ? plan : undefined);
  return held && plan && wayOut(first, held, isOnly);
}

/**
 * How long a yes to usage credits is good for, after a sentence that says until when
 * the plan is used up. It ends then, and in any case after a day.
 */
function yesHolds(resetsAt: number | null, now = Date.now()): string {
  const left = resetsAt === null ? 0 : resetsAt - now;
  return left > 0 && left <= LONGEST_YES
    ? "until then"
    : "for 24 hours at most";
}

/** `held` is undefined for an agent that isn't there any more. */
export function askAboutPlan(
  { code, plan }: Question,
  held: Held | undefined,
  { isBack, isRenewed, isOnly }: Since,
): Asked {
  const name = held?.name ?? "An agent";
  const again = "Try again";
  const waits = `${name} waits until you try again.`;
  if (held && !isPlan(held.provider))
    return {
      title: `${name} answers with another model now.`,
      text: `It comes from ${providerName(held.provider)} and not from that plan. Try again, and the answer comes.`,
      yes: again,
      waits,
    };
  const whose =
    held && isPlan(held.provider) ? yourPlan(held.provider) : "your plan";
  const other = held && wayOut("model", held, isOnly);
  const limit = plan?.limit ?? null;
  const used = plan?.used ?? 0;
  const resetsAt = plan?.resets_at ?? null;
  const isUsedUp =
    held && isPlan(held.provider)
      ? isUsedUpWords(held.provider, resetsAt)
      : `${upper(whose)} is ${usedUpWords(resetsAt)}.`;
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
          waits,
        };
      return {
        title: isUsedUp,
        text: isOnly
          ? "You can wait, or add another way to get models."
          : `You can wait, or give ${name} another model.`,
        yes: again,
        ...(other && { link: other }),
      };
    }
    case "plan_usage_credits":
      return {
        title: "Continue with usage credits? They cost money.",
        text: `${isUsedUp} A yes is for this session only, ${yesHolds(resetsAt)}. ${creditsCost(true)}`,
        yes: "Use credits",
        ...(other && { other }),
        waits: `${name} waits for your answer about usage credits.`,
      };
  }
  if (isBack)
    return {
      title: `${name} can answer now.`,
      text: `${upper(whose)} is there again. Try again, and the answer comes.`,
      yes: again,
      waits,
    };
  const [title, text, first, alone = text] = TROUBLES[code] ?? [
    () => `${name} can't be asked right now.`,
    explainCode(code),
    undefined,
  ];
  const link = held && wayOut(first, held, isOnly);
  const until = untilWhat(first, isOnly);
  return {
    title: title(name),
    text: isOnly ? alone : text,
    yes: again,
    ...(link && { link }),
    ...(until && { waits: `${name} waits until ${until}.` }),
  };
}

/** Undefined for a tool that has to come first. The engine says that by itself. */
function untilWhat(first: First, isOnly: boolean): string | undefined {
  if (first === undefined) return "you try again";
  if (first === "model")
    return isOnly ? "you try again" : "you try again or choose another model";
  if ("maker" in first) return undefined;
  // A sign-in alone doesn't send anything, and the title only speaks of that.
  return first === OPEN
    ? "you use that plan again"
    : "you sign in and try again";
}
