// What the plan tab of each session shows, for as long as the window is there:
// the page, one thing of it that is opened on all of the tab, everything in the
// project, or what the plan leads to. A session that is looked at again has it as
// it was left.

import { useSyncExternalStore } from "react";
import { DOC, RUN } from "../../nav/places.ts";

type What = typeof DOC | typeof RUN;
/**
 * One of the documents, or what a build was asked for, each by its id. It is the
 * end of its address as well.
 */
export type Opened = `${What}/${string}`;
export type PlanView = "page" | Opened | "everything" | "handoff";

export const viewOfDocument = (id: string): Opened => `${DOC}/${id}`;
export const viewOfRun = (id: string): Opened => `${RUN}/${id}`;

/** What it is that is opened. Undefined for all that has no address of its own. */
export function openedIn(
  view: string,
): { what: What; id: string; opened: Opened } | undefined {
  const [what, id] = view.split("/");
  if ((what !== DOC && what !== RUN) || !id) return undefined;
  return { what, id, opened: `${what}/${id}` };
}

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
