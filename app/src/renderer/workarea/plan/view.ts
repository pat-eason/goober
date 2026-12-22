// What the plan tab of each session shows, for as long as the window is there:
// the page, everything in the project, or what the plan leads to. A session that
// is looked at again has it as it was left.

import { useSyncExternalStore } from "react";

export type PlanView = "page" | "everything" | "handoff";

const views = new Map<string, PlanView>();
const listeners = new Set<() => void>();

/** Only because of a click or a key. */
export function showView(session: string, view: PlanView): void {
  views.set(session, view);
  for (const listener of [...listeners]) listener();
}

function watch(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

export const usePlanView = (session: string): PlanView =>
  useSyncExternalStore(watch, () => views.get(session) ?? "page");

/** How far each of them was scrolled, for when it is on the page again. */
export const scrolled = new Map<string, number>();
