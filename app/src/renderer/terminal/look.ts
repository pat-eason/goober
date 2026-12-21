// How terminals look, taken from the tokens of the app. So a terminal follows
// the palette, the typeface for code and its size without a setting of its own.

import type { Look } from "./emulator/view.ts";
import { terminalTheme } from "./tokens/ansi.ts";

/** `size` is for the benchmark, which needs so many characters in a pane. */
export function readLook(size?: number, readAloud = false): Look {
  const style = getComputedStyle(document.documentElement);
  const value = (name: string) => style.getPropertyValue(name).trim();
  return {
    fontFamily: value("--font-code"),
    fontSize: size ?? Number(value("--code-size")),
    theme: terminalTheme(
      style.colorScheme === "light" ? "light" : "dark",
      (token) => value(`--color-${token}`),
    ),
    minimumContrastRatio: Number(value("--least-contrast")) || 1,
    readAloud,
  };
}

/** Called whenever a token may have another value. */
export function watchTokens(changed: () => void): () => void {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true });
  return () => observer.disconnect();
}
