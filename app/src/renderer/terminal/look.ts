// How terminals look, taken from the tokens of the app. So a terminal follows
// the palette, the typeface for code and the size of text without a setting of
// its own.

import type { Look } from "./emulator/view.ts";
import { terminalTheme } from "./tokens/ansi.ts";

/** As in the engine's settings, for when those are not there yet. */
export const USUAL_SIZE = 13;

/** `size` is the one that the user has chosen, before the scale of all text. */
export function readLook(size = USUAL_SIZE, readAloud = false): Look {
  const style = getComputedStyle(document.documentElement);
  const value = (name: string) => style.getPropertyValue(name).trim();
  return {
    fontFamily: value("--font-code"),
    fontSize: size * (Number(value("--text-scale")) || 1),
    theme: terminalTheme((token) => value(`--color-${token}`)),
    readAloud,
  };
}

/** Called whenever a token may have another value. */
export function watchTokens(changed: () => void): () => void {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true });
  return () => observer.disconnect();
}
