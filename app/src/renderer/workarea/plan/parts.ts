// What the plan of a session is made of. Whoever has something for it registers a
// part here once, and the page treats all of them alike: it says how much there
// is, puts one below the other, and makes the list of everything in the project.
// No part has a tab, an address or a switch of its own.

import type { PlanDocument, Project, Session, Task } from "@goober/protocol";
import { type ComponentType, useSyncExternalStore } from "react";

/** An answer that somebody looks at. Undefined until it is known. */
export interface Watched<T> {
  watch: (changed: () => void) => () => void;
  now: () => T | undefined;
}

/** How many there are, by whose plan they are in. */
export interface Covers {
  /** In the plan of this session. */
  here: number;
  /** In those of the other sessions of the project. */
  others: number;
  /** In the project and in no plan. */
  none: number;
}

/** In `groups`, for what is in no plan. */
export const NO_SESSION = "none";

export interface PlanPartProps {
  session: Session;
  project: Project;
  /** Otherwise it can be read, and things can be taken out of it. */
  isOpen: boolean;
  /**
   * There is nothing in the plan that could be built. Then what fills it is what
   * the page is for, and handing it off is not.
   */
  isBare: boolean;
}

export interface PlanGroupProps {
  project: Project;
  /** In whose tab this is. */
  here: Session;
  /** Whose plan it is. Undefined for what is in none. */
  session: Session | undefined;
  isOpen: boolean;
}

export interface PlanPart {
  id: string;
  /** Its heading on the page. */
  label: string;
  /** Where it stands. The smallest comes first. */
  order: number;
  /** What one and several of them are called, as in "7 tasks". */
  nouns: readonly [one: string, many: string];
  covers: (project: string, session: string) => Watched<Covers>;
  /**
   * What it has here can be built, as it is. With "there" the button for that is
   * where the thing itself is, so the top of the page has none.
   */
  canBuild?: (
    project: string,
    session: string,
  ) => Watched<"no" | "yes" | "there">;
  /** It has headings of its own, and nothing around it. */
  hasHeadings?: true;
  /** Beside its heading, such as the button that adds one. */
  Head?: ComponentType<PlanPartProps>;
  Panel: ComponentType<PlanPartProps>;
  /** How many there are to show in each plan of the project, by its session. */
  groups: (project: string) => Watched<ReadonlyMap<string, number>>;
  /** Those of one plan, in the list of everything in the project. */
  Group: ComponentType<PlanGroupProps>;
  /** Of the whole project, below that list. */
  Rest?: ComponentType<{ project: Project }>;
  /** One of its things on all of the tab, for which it has an address. */
  Opened?: ComponentType<{
    id: string;
    session: Session;
    project: Project;
    back: () => void;
  }>;
  /** Something is written there and not saved, so closing the tab asks. */
  unsaved?: {
    has: (session: string) => boolean;
    watch: (changed: () => void) => () => void;
  };
}

/**
 * What the plan leads to: another state of the same tab. The page shows its
 * `Action`, and `back` leads to the page again. It is not in the list of
 * everything in the project, because it is about one plan.
 */
export interface HandoffStep {
  Action: ComponentType<{
    session: Session;
    project: Project;
    /** It is what the page is for, now that there is something in the plan. */
    isMain: boolean;
    go: () => void;
  }>;
  /** The same for one plan document, beside its other buttons. */
  OfDocument?: ComponentType<{
    document: PlanDocument;
    session: Session;
    project: Project;
  }>;
  Panel: ComponentType<{
    session: Session;
    project: Project;
    back: () => void;
  }>;
  /** What is at work on this plan now, at the top of its page. */
  AtWork?: ComponentType<{ session: Session }>;
  /** What was started from this plan, at the end of its page. */
  Started?: ComponentType<{ session: Session; project: Project }>;
  /** What one of these was asked for, on all of the tab. */
  Asked?: ComponentType<{
    run: string;
    session: Session;
    project: Project;
    back: () => void;
  }>;
  /** In an opened task: the way to what was started with it, if anything was. */
  OfTask?: ComponentType<{ task: Task }>;
  /**
   * In the plan of which session it can be read what this run was asked for. Null for
   * one that was handed no plan.
   */
  askedIn?: (run: string) => Watched<string | null>;
}

interface Registered {
  parts: readonly PlanPart[];
  step: HandoffStep | undefined;
}

let registered: Registered = { parts: [], step: undefined };
const listeners = new Set<() => void>();

function set(next: Registered): void {
  registered = next;
  for (const listener of [...listeners]) listener();
}

/** Once for each part. */
export function registerPlanPart(part: PlanPart): void {
  if (registered.parts.some(({ id }) => id === part.id))
    throw new Error(`the plan has a part called ${part.id} already`);
  const parts = [...registered.parts, part].sort((a, b) => a.order - b.order);
  set({ ...registered, parts });
}

/** There is one at most. */
export function registerHandoffStep(step: HandoffStep): void {
  if (registered.step !== undefined)
    throw new Error("the plan leads somewhere already");
  set({ ...registered, step });
}

export const planParts = (): readonly PlanPart[] => registered.parts;

function watch(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

export const useRegistered = (): Registered =>
  useSyncExternalStore(watch, () => registered);
