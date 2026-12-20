// Which tabs a place in the app has, and which of them is on display.
//
// A tab only says what kind of thing it shows and which one. What kinds there
// are is up to the page that has the tabs: see workbench.tsx.

import { create } from "zustand";

export interface Tab {
  /** Such as `shell`. */
  kind: string;
  /** Of the thing itself. For a shell, that of its terminal. */
  id: string;
}

/** One row of tabs. A split, or a group beside another, would be a new `is`. */
export interface Layout {
  is: "tabs";
  tabs: readonly Tab[];
  /** Key of the one on display. Undefined only when there is none. */
  shown: string | undefined;
}

export const keyOf = ({ kind, id }: Tab): string => `${kind}/${id}`;

export const EMPTY: Layout = { is: "tabs", tabs: [], shown: undefined };

/**
 * The same layout with the tabs that there are now: each keeps its place, new
 * ones come last, and when the one on display is gone, its neighbour is next.
 */
export function arrange(layout: Layout, now: readonly Tab[]): Layout {
  const there = new Set(now.map(keyOf));
  const before = new Set(layout.tabs.map(keyOf));
  const tabs = [
    ...layout.tabs.filter((tab) => there.has(keyOf(tab))),
    ...now.filter((tab) => !before.has(keyOf(tab))),
  ];
  const { shown } = layout;
  if (shown !== undefined && there.has(shown))
    return { is: "tabs", tabs, shown };
  const at = layout.tabs.findIndex((tab) => keyOf(tab) === shown);
  const isHere = (tab: Tab) => there.has(keyOf(tab));
  const next =
    at < 0
      ? tabs[0]
      : (layout.tabs.slice(at).find(isHere) ??
        layout.tabs.slice(0, at).findLast(isHere) ??
        tabs[0]);
  return { is: "tabs", tabs, shown: next && keyOf(next) };
}

/** The one so many places further, from the last one on to the first. */
export function neighbour(
  { tabs, shown }: Layout,
  step: number,
): Tab | undefined {
  const at = tabs.findIndex((tab) => keyOf(tab) === shown);
  return tabs.at((at + step) % tabs.length);
}

interface Kept {
  layout: Layout;
  /** Counts how often the user turned to a tab to use it, by key. */
  turned: Readonly<Record<string, number>>;
}

const NOTHING: Kept = { layout: EMPTY, turned: {} };

/**
 * By place. Kept while the window is open, and what is on display also when the
 * page is loaded again. Which terminals there are is for the engine to say.
 */
const useKept = create<Record<string, Kept>>()(() => ({}));

const storageKey = (place: string) => `tabs ${place}`;

const keptOf = (place: string): Kept =>
  useKept.getState()[place] ?? {
    ...NOTHING,
    layout: {
      ...EMPTY,
      shown: sessionStorage.getItem(storageKey(place)) ?? undefined,
    },
  };

/** With these tabs. Call it again whenever there are others. */
export function setTabs(place: string, now: readonly Tab[]): void {
  const kept = keptOf(place);
  useKept.setState({
    [place]: { ...kept, layout: arrange(kept.layout, now) },
  });
}

/**
 * Put a tab on display, also one that is not there yet. `use` says that the
 * user wants to go on in it, so it gets the keyboard.
 */
export function showTab(place: string, tab: Tab, use = false): void {
  const { layout, turned } = keptOf(place);
  const key = keyOf(tab);
  sessionStorage.setItem(storageKey(place), key);
  const { tabs } = arrange(layout, [
    ...layout.tabs.filter((each) => keyOf(each) !== key),
    tab,
  ]);
  useKept.setState({
    [place]: {
      layout: { is: "tabs", tabs, shown: key },
      turned: use ? { ...turned, [key]: (turned[key] ?? 0) + 1 } : turned,
    },
  });
}

/** As it is right now. */
export const layoutOf = (place: string): Layout => keptOf(place).layout;

export const useTabs = (place: string): Kept =>
  useKept((all) => all[place]) ?? NOTHING;
