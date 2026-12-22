// The user was at something, and went away from it only for what waits. Those
// steps in the history of the window are known here, so that the top bar can
// have the way back for as long as they are at one of them. Coming back to one
// later is the same.

import { useSyncExternalStore } from "react";

/** It stays the same when the address or the state of a step is replaced. */
const stepNow = (): string | undefined => navigation.currentEntry?.key;

const visits = new Set<string>();
const watching = new Set<() => void>();

/** `go` leads somewhere at once. Where they are already, it is no visit. */
export function visit(go: () => void): void {
  const before = stepNow();
  go();
  const now = stepNow();
  if (now === undefined || now === before) return;
  visits.add(now);
  for (const each of [...watching]) each();
}

function watch(changed: () => void): () => void {
  watching.add(changed);
  navigation.addEventListener("currententrychange", changed);
  return () => {
    watching.delete(changed);
    navigation.removeEventListener("currententrychange", changed);
  };
}

const isVisit = (): boolean => visits.has(stepNow() ?? "");

/** Whether Back leads to what they were doing. */
export const useIsVisit = (): boolean => useSyncExternalStore(watch, isVisit);
