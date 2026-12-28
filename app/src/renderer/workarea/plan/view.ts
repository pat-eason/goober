// What the plan tab of each session shows, for as long as the window is there:
// the page, one of the documents in it, everything in the project, or what the plan
// leads to. A session that is looked at again has it as it was left.

import { useSyncExternalStore } from "react";

/** One of the documents, by its id. */
type Opened = `doc/${string}`;
export type PlanView = "page" | Opened | "everything" | "handoff";

const DOC = "doc/";
export const viewOfDocument = (id: string): PlanView => `${DOC}${id}`;
/** Undefined when it is no document that is shown. */
export const documentIn = (view: PlanView): string | undefined =>
  view.startsWith(DOC) ? view.slice(DOC.length) : undefined;

const views = new Map<string, PlanView>();
const listeners = new Set<() => void>();

/** Only because of a click or a key. */
export function showView(session: string, view: PlanView): void {
  if (planView(session) === view) return;
  views.set(session, view);
  for (const listener of [...listeners]) listener();
}

export const planView = (session: string): PlanView =>
  views.get(session) ?? "page";

export function watchViews(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

export const usePlanView = (session: string): PlanView =>
  useSyncExternalStore(watchViews, () => planView(session));

/** How far each of them was scrolled, for when it is on the page again. */
export const scrolled = new Map<string, number>();
