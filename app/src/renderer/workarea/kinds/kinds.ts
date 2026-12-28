// What the work area knows of what is in its tabs. Each kind says it once, with
// `registerKind`, and the area treats all of them alike: they open, move, stack
// and close in the same way.
//
// A kind has no say in its icon. That goes by its name alone: see icon.tsx.

import type { Place, TabKind } from "@goober/protocol";
import { type ComponentType, useMemo, useSyncExternalStore } from "react";
import { KIND_WORDS } from "./icon.tsx";

/** What there is to say about one of its kind. */
export interface TabFacts {
  /**
   * From the user or from Goober, with hidden characters written out. Only a
   * file is called what it is called on the drive, by whoever made it, and a
   * coding tool what it says that it works on, with `given` beside it.
   */
  name: string;
  /** The name is from the program in it, which can say anything. */
  given?: {
    /** What the user knows that program by. */
    by: string;
    /** All of what it says. The name can be the beginning of it. */
    all: string;
    /** It is what it said last, and nobody says it any more. */
    last?: true;
  };
  /** The end of the name when it says the most, so it is never cut. */
  tail?: string;
  /** What ran in it doesn't any more. */
  over?: boolean;
  /** What it ended with, if that was not 0. So the one that failed is found. */
  status?: number;
  /** It is at work. Whether it waits for the user is for data/marks.ts. */
  works?: boolean;
  /**
   * - `at_once`: closing loses nothing.
   * - `asks`: only `closeIfIdle` can tell. If it can't, `Closing` asks first.
   * - `not_now`: it goes on, and `stays` says so.
   * - `never`: it belongs here.
   */
  closes: "at_once" | "asks" | "not_now" | "never";
}

/** As the user knows it, in one piece. */
export const fullName = ({ name, tail = "" }: TabFacts): string => name + tail;

export interface PanelProps {
  /** The id of what it shows. Null only for a session that is still to come. */
  id: string | null;
  place: Place;
  /** The project of the place, if it has one. */
  project: string | undefined;
  facts: TabFacts;
  /** It stays there when it is not shown, if the kind is one to `keep`. */
  shown: boolean;
  /** Its room is changing right now, and it is not the time to follow. */
  held: boolean;
  /** Grows each time the user turns to it and wants the keyboard in it. */
  turned: number;
  /** The same as the button on the tab. Undefined when it cannot be closed. */
  close: (() => void) | undefined;
}

/**
 * Why the user has to be asked: something goes on in it, or nobody can tell
 * whether anything does.
 */
export type Doubt = "busy" | "unknown";

export interface ClosingProps {
  id: string;
  facts: TabFacts;
  why: Doubt;
  /** Take the tab away. */
  remove: () => Promise<void>;
  /** The question is over, whatever the user has said. */
  done: () => void;
}

export interface Kind {
  kind: TabKind;
  facts: (id: string | null) => TabFacts;
  /** Hear of whatever can change `facts`. */
  watch: (changed: () => void) => () => void;
  Panel: ComponentType<PanelProps>;
  /** Keep the panel while another tab is in front of it. */
  keep: boolean;
  /**
   * Given when the user can name one. An empty name goes back to the one that
   * Goober has for it.
   */
  rename?: (id: string, name: string) => Promise<unknown>;
  /**
   * End what is in one that `asks`, but only if nothing is lost by it. With a
   * doubt nothing was done, and the user is asked.
   */
  closeIfIdle?: (id: string) => Promise<Doubt | undefined>;
  Closing?: ComponentType<ClosingProps>;
  /** What else goes when a tab is closed that closes at once. */
  close?: (id: string) => Promise<unknown>;
  /** Said when the user wants to close one that stays. */
  stays?: string;
}

const kinds = new Map<TabKind, Kind>();
const listeners = new Set<() => void>();
let version = 0;

function changed(): void {
  version += 1;
  for (const listener of listeners) listener();
}

/** Once for each kind that the engine knows, and before the area is drawn. */
export function registerKind(kind: Kind): void {
  if (!Object.hasOwn(KIND_WORDS, kind.kind))
    throw new Error(`there is no kind of tab called ${kind.kind}`);
  if (kinds.has(kind.kind))
    throw new Error(`the kind ${kind.kind} is there already`);
  kinds.set(kind.kind, kind);
  changed();
}

export const kindOf = (kind: TabKind): Kind | undefined => kinds.get(kind);

/** A layout can have a kind in it that only a newer Goober can show. */
const UNKNOWN: Record<TabKind, TabFacts> = Object.fromEntries(
  Object.entries(KIND_WORDS).map(([kind, name]) => [
    kind,
    { name, closes: kind === "session" ? "never" : "at_once" },
  ]),
) as Record<TabKind, TabFacts>;

/** This one hasn't even heard of it. Closing its tab ends nothing. */
const NEWER: TabFacts = { name: "Unknown tab", closes: "at_once" };

export const factsOf = (kind: TabKind, id: string | null): TabFacts =>
  kinds.get(kind)?.facts(id) ?? UNKNOWN[kind] ?? NEWER;

let stops: (() => void)[] = [];

/**
 * All of them together hear of the kinds once. A kind knows its listeners by
 * themselves, so the first one that left would take it from the others as well.
 */
export function watchFacts(listener: () => void): () => void {
  if (listeners.size === 0)
    stops = [...kinds.values()].map((kind) => kind.watch(changed));
  listeners.add(listener);
  return () => {
    if (!listeners.delete(listener) || listeners.size > 0) return;
    for (const stop of stops) stop();
    stops = [];
  };
}

/** Reads what each kind says, and again whenever one of them says otherwise. */
export function useFacts(): typeof factsOf {
  const now = useSyncExternalStore(watchFacts, () => version);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new one for each version.
  return useMemo(() => (kind, id) => factsOf(kind, id), [now]);
}
