// What the app says about each place where agents can get their models. Setup and
// the settings both have it from here. A sentence about a coding tool takes the
// name of the tool from tools/names.ts.

import type { ModelsMissing, PlanUsedUp } from "@goober/protocol";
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
 * What can cost money on a plan. It stands beside the limits, before the first
 * reply: Goober can't know any earlier whether the user has turned that on. The
 * one tells while it answers, and the other never does.
 */
export const USAGE_CREDITS: Readonly<Record<PlanId, string>> = {
  claude_plan: `If usage credits are on for your ${PLAN_NAMES.claude_plan} account, replies can cost money once the plan is used up. Goober sees that only when the first of these replies has begun. That one runs to its end, and then Goober asks you.`,
  chatgpt: `If your ${PLAN_NAMES.chatgpt} account has credits, ${COMPANIES.openai} can use them once the plan is used up. Goober can't see that. These two limits are what stops it.`,
};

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
  /** What is not as it should be with one that is there. It has its own line. */
  but?: string;
  /** It asks for nothing, so it is no louder than what is around it. */
  isSoft?: true;
}

/** "used up until 3:40 PM". No time is said that didn't come with it. */
export const usedUpWords = (at: number | null, now = Date.now()): string =>
  at !== null && at > now ? `used up ${untilAt(at, now)}` : "used up for now";

/**
 * In a sentence of its own. ChatGPT refuses one kind of request at a time and not
 * all of them, and says no time.
 */
export const isUsedUpWords = (plan: PlanId, at: number | null): string =>
  plan === "chatgpt"
    ? `${PLAN_NAMES.chatgpt} says that there's no usage left for this right now.`
    : `${upper(yourPlan(plan))} is ${usedUpWords(at)}.`;

/** The same for a plan that may have something left. */
const usedUp = (used: PlanUsedUp | null): string | undefined =>
  used !== null && isUsedUp(used) ? usedUpWords(used.resets_at) : undefined;

function claudeWords(fact: Facts["claude_plan"]): Found | undefined {
  if (fact.is === "absent") return undefined;
  if (fact.is === "looking")
    return { text: `Looking for ${TOOL}`, isSoft: true };
  if (fact.is === "ready") {
    const { plan, used_up } = fact;
    const kind = KINDS[plan ?? ""];
    const over = usedUp(used_up);
    const signedIn = `${TOOL} is signed in with your ${kind ? `${kind} ` : ""}plan`;
    const text = `${signedIn}.`;
    if (over === undefined) return { text };
    const pays = used_up?.credits === "allowed";
    return {
      text,
      but: `It is ${over}.${pays ? " Sessions in which you said yes use your usage credits." : ""}`,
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

/** In place of the models of a plan whose list isn't there. */
export interface Unlisted {
  text: string;
  /**
   * What gets it: to ask again, or first the limits, or something in the row of that
   * plan. Without one there is nothing to do but wait.
   */
  next?: "again" | "limits" | "row";
}

const BY_ID = "You can enter a model by its id below.";
const MAKER = COMPANIES[BEHIND.chatgpt];

/** While they are asked for the first time. The other places are there already. */
export const COMING: Unlisted = {
  text: `Getting the list of its models from ${MAKER}.`,
};

const NOT_YET: Unlisted = {
  text: `The list of its models isn't here yet. ${BY_ID}`,
  next: "again",
};

/** Each reason of the engine. Whoever is signed out reads that in place of these. */
const UNLISTED = {
  chatgpt_not_asked: NOT_YET,
  plan_limits_not_set: {
    text: "The list of its models comes once your limits for plans are chosen.",
    next: "limits",
  },
  chatgpt_off: {
    text: "Agents don't use this plan now, so the list of its models isn't here.",
    next: "row",
  },
  chatgpt_signed_out: {
    text: "The list of its models comes once you are signed in.",
    next: "row",
  },
  chatgpt_sign_in_again: {
    text: `Your sign-in with ${PLAN_NAMES.chatgpt} is over. The list of its models comes once you sign in again.`,
    next: "row",
  },
  chatgpt_unreachable: {
    text: `Goober couldn't reach ${PLAN_NAMES.chatgpt}, so the list of its models isn't here. ${BY_ID}`,
    next: "again",
  },
  chatgpt_keychain: {
    text: `The Mac Keychain didn't let Goober use your sign-in with ${PLAN_NAMES.chatgpt}, so the list of its models isn't here. Unlock it, or allow Goober when macOS asks.`,
    next: "again",
  },
  chatgpt_setting_unread: {
    text: `Goober couldn't read its own settings, so it didn't ask ${MAKER} for the list of its models. Restart Goober if that stays.`,
    next: "again",
  },
  chatgpt_not_eligible: {
    text: `${MAKER} doesn't let this ${PLAN_NAMES.chatgpt} account answer in other apps, so the list of its models isn't here. You can sign in with another account.`,
    next: "row",
  },
  chatgpt_not_allowed: {
    text: `${MAKER} doesn't let Goober use your ${PLAN_NAMES.chatgpt} plan for this, so the list of its models isn't here. Sign out and in again once.`,
    next: "row",
  },
  chatgpt_unavailable: {
    text: `${MAKER} didn't give Goober the list of its models, for a reason that Goober doesn't know. ${BY_ID}`,
    next: "again",
  },
  chatgpt_failed: {
    text: `The list of its models didn't come from ${MAKER} this time. ${BY_ID}`,
    next: "again",
  },
} as const satisfies Record<ModelsMissing, Unlisted>;

/** `code` is what the engine says about why. A later one can have another. */
export const unlistedWords = (code: string | undefined): Unlisted =>
  code !== undefined && Object.hasOwn(UNLISTED, code)
    ? UNLISTED[code as ModelsMissing]
    : NOT_YET;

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
