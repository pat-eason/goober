// Where the model of an agent can come from, and what each is called.

import { PLAN_NAMES } from "../tools/names.ts";

/** Who runs the models, by the names that the engine stores their keys under. */
export const COMPANIES = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  fireworks: "Fireworks",
} as const;

/** A proxy that the user runs. Its key belongs to its address. */
export const LITELLM = "litellm";

/** Where the model of an agent can come from. */
export const PROVIDERS = { ...COMPANIES, [LITELLM]: "LiteLLM" } as const;

/** Plans that the user pays for by the month. They are no key, and need none. */
export const PLANS = ["claude_plan", "chatgpt"] as const;
export type PlanId = (typeof PLANS)[number];

export const isPlan = (provider: string): provider is PlanId =>
  (PLANS as readonly string[]).includes(provider);

/** In a sentence: "Using your Claude plan". */
export const yourPlan = (plan: PlanId): string =>
  `your ${PLAN_NAMES[plan]} plan`;

/** Whose settings hold for what is sent there. */
export const BEHIND: Readonly<Record<PlanId, Company>> = {
  claude_plan: "anthropic",
  chatgpt: "openai",
};

export type Company = keyof typeof COMPANIES;
export type Provider = keyof typeof PROVIDERS | PlanId;

export const companyOptions = Object.entries(COMPANIES) as [Company, string][];

/** A later engine can know one that this app doesn't. */
export const providerName = (provider: string): string =>
  isPlan(provider)
    ? yourPlan(provider)
    : (PROVIDERS[provider as keyof typeof PROVIDERS] ?? provider);
