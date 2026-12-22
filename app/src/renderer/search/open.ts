// Command and K, from every screen and over a terminal, where Command is never
// for the program. The menu of the app has it too, which is how it works on a
// keyboard whose K is somewhere else.

import { create } from "zustand";

interface State {
  open: boolean;
  /** How often somebody wanted it where it doesn't open. See `toggleSearch`. */
  refused: number;
}

export const useSearchState = create<State>()(() => ({
  open: false,
  refused: 0,
}));

/** The window of the app that is in front of everything, if there is one. */
export const openDialog = (): HTMLDialogElement | null =>
  document.querySelector("dialog[open]");

/**
 * Open it, or close it if it is open.
 *
 * It does not open over another window of the app. That one asks something, and
 * a result would lead away from it: what was typed there would be gone, or a
 * question about money or a deletion would be left behind without an answer. It
 * says so in that window, so that the key is not simply dead.
 */
export function toggleSearch(): void {
  const { open, refused } = useSearchState.getState();
  if (open) closeSearch();
  else if (openDialog()) useSearchState.setState({ refused: refused + 1 });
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
    // The others lead somewhere, and nobody would see it behind the search.
    else if (choice !== "standard_look") closeSearch();
  });
}
