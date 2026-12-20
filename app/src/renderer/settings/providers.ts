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

export type Company = keyof typeof COMPANIES;
export type Provider = keyof typeof PROVIDERS;

export const companyOptions = Object.entries(COMPANIES) as [Company, string][];

/** A later engine can know one that this app doesn't. */
export const providerName = (provider: string): string =>
  PROVIDERS[provider as Provider] ?? provider;
