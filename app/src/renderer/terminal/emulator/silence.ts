// Keeps xterm.js from doing what a program asks of the terminal beyond drawing.
//
// What a program prints may come from anywhere: a file, a website, a log. The
// engine has a screen of its own that answers questions, so an answer from here
// would be a second one, typed into whatever runs by then. And nothing printed
// may reach the clipboard or the window. See "Escape sequences" in
// docs/PROTOCOL.md.

import type { IDisposable, IParser } from "@xterm/xterm";

/** Sets or asks for: a palette colour, text, background, cursor. */
const COLORS = [4, 10, 11, 12];
/** Back to what it was: the palette, text, background, cursor. */
const COLOR_RESETS = [104, 110, 111, 112];

/**
 * Colours that a program may redefine in a second. Each time, all pictures of
 * characters are made again. A theme sets 19 at once.
 */
const REDEFINITIONS = 64;
const WINDOW_MS = 1000;

/**
 * Take every question and request out. Handlers that are added later come
 * first in xterm.js, and one that returns true is also the last.
 */
export function silence(
  parser: IParser,
  now: () => number = () => performance.now(),
): IDisposable[] {
  const swallow = () => true;
  let windowStart = Number.NEGATIVE_INFINITY;
  let redefined = 0;
  const tooOften = () => {
    if (now() - windowStart >= WINDOW_MS) {
      windowStart = now();
      redefined = 0;
    }
    redefined += 1;
    return redefined > REDEFINITIONS;
  };
  return [
    // Device attributes: what kind of terminal this is.
    parser.registerCsiHandler({ final: "c" }, swallow),
    parser.registerCsiHandler({ prefix: ">", final: "c" }, swallow),
    parser.registerCsiHandler({ prefix: "=", final: "c" }, swallow),
    parser.registerCsiHandler({ prefix: ">", final: "q" }, swallow),
    parser.registerEscHandler({ final: "Z" }, swallow),
    // Status, and where the cursor is.
    parser.registerCsiHandler({ final: "n" }, swallow),
    parser.registerCsiHandler({ prefix: "?", final: "n" }, swallow),
    // Modes and settings: DECRQM, DECRQSS, XTGETTCAP, the kitty keyboard.
    parser.registerCsiHandler({ intermediates: "$", final: "p" }, swallow),
    parser.registerCsiHandler(
      { prefix: "?", intermediates: "$", final: "p" },
      swallow,
    ),
    parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow),
    parser.registerDcsHandler({ intermediates: "+", final: "q" }, swallow),
    parser.registerCsiHandler({ prefix: "?", final: "u" }, swallow),
    // The window: its size, place, state and title.
    parser.registerCsiHandler({ final: "t" }, swallow),
    // The clipboard.
    parser.registerOscHandler(52, swallow),
    // Asking for a colour. Setting one is drawing, so that is for xterm.js.
    ...COLORS.map((code) =>
      parser.registerOscHandler(
        code,
        (data) => data.split(";").includes("?") || tooOften(),
      ),
    ),
    ...COLOR_RESETS.map((code) => parser.registerOscHandler(code, tooOften)),
  ];
}
