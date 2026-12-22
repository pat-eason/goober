// Command and K, from every screen and over a terminal, where Command is never
// for the program. The menu of the app has it too, which is how it works on a
// keyboard whose K is somewhere else.

import { create } from "zustand";

interface State {
  open: boolean;
  /** What a key said that does nothing here, and how often there was one. */
  refused: { says: string; times: number };
}

export const useSearchState = create<State>()(() => ({
  open: false,
  refused: { says: "", times: 0 },
}));

/** The window of the app that is in front of everything, if there is one. */
export const openDialog = (): HTMLDialogElement | null =>
  document.querySelector("dialog[open]");

/** For a key that would lead away from that window. It is not simply dead. */
export const sayInDialog = (says: string): void =>
  useSearchState.setState(({ refused: { times } }) => ({
    refused: { says, times: times + 1 },
  }));

/**
 * Open it, or close it if it is open.
 *
 * It does not open over another window of the app. That one asks something, and
 * a result would lead away from it: what was typed there would be gone, or a
 * question about money or a deletion would be left behind without an answer. It
 * says so in that window.
 */
export function toggleSearch(): void {
  if (useSearchState.getState().open) closeSearch();
  else if (openDialog()) sayInDialog("Search opens once this is closed.");
  else useSearchState.setState({ open: true });
}

export const closeSearch = (): void => useSearchState.setState({ open: false });

const isForSearch = (event: KeyboardEvent): boolean =>
  event.key.toLowerCase() === "k" &&
  event.metaKey &&
  !event.altKey &&
  !event.ctrlKey &&
  !event.shiftKey;

/** Called once, when the page begins. */
export function listenForSearch(): void {
  window.addEventListener(
    "keydown",
    (event) => {
      if (!isForSearch(event)) return;
      // The menu has the same keys, and gets what the page does not take.
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) toggleSearch();
    },
    { capture: true },
  );
  window.goober.onMenu((choice) => {
    if (choice === "search") toggleSearch();
    // The others lead somewhere, and nobody would see it behind the search. The
    // way to what waits closes it by itself: see inbox/next.ts.
    else if (choice !== "standard_look" && choice !== "next_waiting")
      closeSearch();
  });
}
