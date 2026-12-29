// What a key of each company looks like. It only says when a text that was pasted can
// be nothing else than all of a key. What doesn't look like one can still be saved.

import type { Company } from "./providers.ts";

const SHAPES: Readonly<Record<Company, RegExp>> = {
  anthropic: /^sk-ant-[\w-]{20,}$/,
  // Those of others begin like that too, and say whose they are after it.
  openai: /^sk-(?!ant-|or-)[\w-]{20,}$/,
  fireworks: /^fw_\w{20,}$/,
};

export const isWholeKey = (company: Company, text: string): boolean =>
  SHAPES[company].test(text);
