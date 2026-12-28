// What the user is writing as an answer of their own, by decision. It is there
// again when they come back from another tab, and it is the same in every place
// that shows the decision. It is for as long as the window is there.

import { useSyncExternalStore } from "react";

const texts = new Map<string, string>();
const listeners = new Set<() => void>();

/** Undefined takes it away. */
export function write(decision: string, text: string | undefined): void {
  if (text === undefined) texts.delete(decision);
  else texts.set(decision, text);
  for (const listener of [...listeners]) listener();
}

function watch(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

/** Undefined while nobody is writing one. */
export const useOwnText = (decision: string): string | undefined =>
  useSyncExternalStore(watch, () => texts.get(decision));
