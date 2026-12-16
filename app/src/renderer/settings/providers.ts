/** Who runs the models, by the names that the engine stores their keys under. */
export const PROVIDERS = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  fireworks: "Fireworks",
} as const;

export type Provider = keyof typeof PROVIDERS;

export const providerOptions = Object.entries(PROVIDERS) as [
  Provider,
  string,
][];

/** A later engine can know one that this app doesn't. */
export const providerName = (provider: string): string =>
  PROVIDERS[provider as Provider] ?? provider;
