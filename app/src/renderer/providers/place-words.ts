// What the app says about each place where agents can get their models. Setup and
// the settings both have it from here. A sentence about a coding tool takes the
// name of the tool from tools/names.ts.

import type { PlanUsedUp } from "@goober/protocol";
import { plainName } from "../identifiers/names.tsx";
import { untilAt } from "../inbox/later.ts";
import {
  BEHIND,
  COMPANIES,
  LITELLM,
  PLANS,
  type PlanId,
  PROVIDERS,
  yourPlan,
} from "../settings/providers.ts";
import { nameOf, PLAN_NAMES, PLAN_TOOLS } from "../tools/names.ts";
import {
  type Facts,
  isUsedUp,
  type PlaceId,
  type Way,
  wayOf,
} from "./places.ts";

const TOOL = nameOf(PLAN_TOOLS.claude_plan);
const list = new Intl.ListFormat("en");

/** At the beginning of a line. */
export const upper = (text: string): string =>
  text.slice(0, 1).toUpperCase() + text.slice(1);

export const PLACE_NAMES: Readonly<Record<PlaceId, string>> = {
  claude_plan: upper(yourPlan("claude_plan")),
  chatgpt: upper(yourPlan("chatgpt")),
  keys: "An API key",
  litellm: PROVIDERS[LITELLM],
};

/** All of them in one sentence, for somebody who has none yet. */
export function whereFrom(facts: Facts): string {
  const plans = PLANS.filter((plan) => facts[plan].is !== "absent").map(
    (plan) => PLAN_NAMES[plan],
  );
  const own = `an API key, or a ${PROVIDERS[LITELLM]} of your own.`;
  return plans.length === 0
    ? upper(own)
    : `Your ${plans.join(" or ")} plan, ${own}`;
}

/** Which plans there are. */
export const PLAN_KINDS = {
  claude_plan: "Pro, Max, Ultra, Team or Enterprise",
  chatgpt: "Plus, Pro, Business or Enterprise",
} as const;

export const COUNTS = "Replies count toward its limits.";

/** Where a plan says how much of it is left. */
export const USAGE_PAGES: Readonly<Record<PlanId, string>> = {
  claude_plan: "https://claude.ai/settings/usage",
  chatgpt: "https://chatgpt.com/settings/usage",
};

/** Who pays, in one line. */
export const paysWords = (facts: Facts): Record<PlaceId, string> => ({
  claude_plan: `${PLAN_KINDS.claude_plan}. ${COUNTS}`,
  // Whoever is signed in there wonders why that isn't found.
  chatgpt:
    facts.chatgpt.is === "ready"
      ? `${PLAN_KINDS.chatgpt}. ${COUNTS}`
      : `${nameOf(PLAN_TOOLS.chatgpt)} uses the same plan. Goober needs its own sign-in.`,
  keys: "From Anthropic, OpenAI or Fireworks. You pay for what is used.",
  litellm: "A proxy of your own.",
});

/**
 * Beside the limits of that plan, before the first reply. Goober can't know any
 * earlier whether the user has turned that on.
 */
export const USAGE_CREDITS = `If usage credits are on for your ${PLAN_NAMES.claude_plan} account, replies can cost money once the plan is used up. Goober sees that only once it has begun. Then it stops and asks you.`;

/**
 * Of replies that are paid with usage credits. The amount isn't told, so a limit in
 * dollars doesn't stop them. Whoever has no such limit doesn't have to hear of one.
 */
export const creditsCost = (hasDollars: boolean): string =>
  `Goober can't see what these replies cost${hasDollars ? ", so no limit in dollars counts them" : ""}.`;

/** So far only what is said in the session goes to a plan. */
export const CANT_READ = (name: string): string =>
  `${name} can't read files yet. On a plan an agent only knows what is said in the session.`;

/** What holds for all that is sent to a plan. */
export const theirSettings = (plan: PlanId): string =>
  `${COMPANIES[BEHIND[plan]]}'s settings for your ${PLAN_NAMES[plan]} account apply there.`;

/** What is kept elsewhere of what agents on that plan read and say. */
export const STORES = `Goober asks ${TOOL} to keep no transcript. What it stores itself is up to ${TOOL}, and ${COMPANIES.anthropic}'s settings for your account apply.`;

/** There can be one more tomorrow. Then it is only "your Claude plan". */
const KINDS: Readonly<Record<string, string | undefined>> = {
  pro: "Pro",
  max: "Max",
  ultra: "Ultra",
  team: "Team",
  enterprise: "Enterprise",
};

const count = (models: number) =>
  models === 1 ? "1 model" : `${models} models`;

/** What was found. What the button says already is not said here as well. */
export interface Found {
  text: string;
  /** It asks for nothing, so it is no louder than what is around it. */
  isSoft?: true;
}

/** "used up until 3:40 PM". No time is said that didn't come with it. */
export const usedUpWords = (at: number | null, now = Date.now()): string =>
  at !== null && at > now ? `used up ${untilAt(at, now)}` : "used up for now";

/** The same for a plan that may have something left. */
const usedUp = (used: PlanUsedUp | null): string | undefined =>
  used !== null && isUsedUp(used) ? usedUpWords(used.resets_at) : undefined;

function claudeWords(fact: Facts["claude_plan"]): Found | undefined {
  if (fact.is === "absent") return undefined;
  if (fact.is === "looking")
    return { text: `Looking for ${TOOL}`, isSoft: true };
  if (fact.is === "ready") {
    const { plan, used_up } = fact;
    const kind = KINDS[plan ?? ""] ?? PLAN_NAMES.claude_plan;
    const over = usedUp(used_up);
    const signedIn = `${TOOL} is signed in with your ${kind} plan`;
    if (over === undefined) return { text: `${signedIn}.` };
    const pays = used_up?.credits === "allowed";
    return {
      text: `${signedIn}. It is ${over}.${pays ? " Sessions in which you said yes use your usage credits." : ""}`,
    };
  }
  switch (fact.why) {
    case "missing":
      return { text: `${TOOL} isn't on this Mac.`, isSoft: true };
    case "too_old":
      return { text: `${TOOL} is too old for this.` };
    case "not_original":
      return {
        text: `Your ${TOOL} isn't signed by ${COMPANIES.anthropic}, so Goober doesn't start it.`,
      };
    case "not_safe":
      return {
        text: `Somebody else on this Mac can change your ${TOOL}, so Goober doesn't start it.`,
      };
    case "unclear":
      return { text: `Goober can't tell whether ${TOOL} is signed in.` };
    case "signed_out":
      return { text: `${TOOL} isn't signed in.` };
    case "pays_with_key":
      return { text: `${TOOL} pays with an API key now, not with a plan.` };
    case "other_sign_in":
      return {
        text: `${TOOL} is signed in some other way now, not with a plan.`,
      };
  }
}

function chatGptWords(fact: Facts["chatgpt"]): Found | undefined {
  if (fact.is === "looking" || fact.is === "absent") return undefined;
  if (fact.is === "ready")
    return {
      text: fact.account
        ? `Signed in as ${plainName({ text: fact.account })}.`
        : "Signed in.",
    };
  switch (fact.why) {
    case "again":
      return { text: fact.text };
    case "unclear":
      return { text: "Goober can't tell whether you are signed in." };
    case "signed_out":
      return undefined;
  }
}

function keyWords(fact: Facts["keys"]): Found | undefined {
  if (fact.is !== "ready") return undefined;
  const names = fact.companies.map((company) => COMPANIES[company]);
  return {
    text: `Your ${list.format(names)} ${names.length === 1 ? "key is" : "keys are"} in the Mac Keychain.`,
  };
}

function liteLlmWords(fact: Facts["litellm"]): Found | undefined {
  if (fact.is === "looking") return undefined;
  if (fact.is === "ready")
    return { text: `${fact.address}, ${count(fact.models)}` };
  switch (fact.why) {
    case "no_address":
      return undefined;
    case "no_key":
      return { text: `${fact.address}, without a key yet` };
    case "no_models":
      return { text: `${fact.address}, without a model yet` };
  }
}

/** What was found, in one line. */
export const foundWords = (
  facts: Facts,
): Record<PlaceId, Found | undefined> => ({
  claude_plan: claudeWords(facts.claude_plan),
  chatgpt: chatGptWords(facts.chatgpt),
  keys: keyWords(facts.keys),
  litellm: liteLlmWords(facts.litellm),
});

/** Beside a plan that agents have: what its replies count toward, if any come. */
export function countsWords({ claude_plan }: Facts, plan: PlanId): string {
  const over =
    plan === "claude_plan" && claude_plan.is === "ready"
      ? usedUp(claude_plan.used_up)
      : undefined;
  return over === undefined ? COUNTS : `It is ${over}.`;
}

/** Why agents with this plan can't answer. The engine looks again by itself. */
export interface PlanAway {
  code: "plan_off" | "plan_away";
  text: string;
  /** What to do in the row of that plan, if it is there and not elsewhere. */
  label?: string;
}

const SIGN_INS: readonly (Way | undefined)[] = [
  "sign_in",
  "change_sign_in",
  "continue",
];

export function planAway(facts: Facts, plan: PlanId): PlanAway | undefined {
  const { is, chosen } = facts[plan];
  // The engine says why, and there is no row to send somebody to.
  if (is === "absent") return undefined;
  // Whoever isn't signed in with ChatGPT hasn't turned it off.
  if (!chosen && (plan === "claude_plan" || is === "ready"))
    return { code: "plan_off", text: "You don't use that plan here now." };
  if (is !== "away") return undefined;
  const found = foundWords(facts)[plan];
  const way = wayOf(facts, plan);
  return {
    code: "plan_away",
    text: found?.text ?? "Goober isn't signed in there.",
    ...(way && SIGN_INS.includes(way) && { label: WAY_WORDS[way] }),
  };
}

/** Those that are used, in a sentence: "your Claude plan and your OpenAI key". */
export function sayPlaces(facts: Facts, used: readonly PlaceId[]): string {
  const names = used.map((id) => {
    if (id === "litellm") return "your LiteLLM";
    if (id !== "keys") return yourPlan(id);
    const { keys } = facts;
    const companies = keys.is === "ready" ? keys.companies : [];
    return `your ${list.format(companies.map((it) => COMPANIES[it]))} ${companies.length === 1 ? "key" : "keys"}`;
  });
  return upper(list.format(names));
}

/** On the button. */
export const WAY_WORDS: Readonly<Record<Way, string>> = {
  use: "Use it",
  sign_in: "Sign in",
  change_sign_in: "Sign in with a plan",
  get: "How to get it",
  update: "How to update it",
  install: "How to install it",
  look_again: "Look again",
  continue: `Continue with ${PLAN_NAMES.chatgpt}`,
  add_key: "Add a key",
  set_up: "Set it up",
};
