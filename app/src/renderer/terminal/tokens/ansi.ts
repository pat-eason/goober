// The colours that a program in a terminal can call by a number. Each of them
// can be read on the ground of a terminal. Only black on a dark one cannot, and
// has to stay dark, because programs print it on top of the others.

import type { ITheme } from "@xterm/xterm";
import type { ColorToken, Palette } from "../../shell/tokens/palette.ts";

export const ANSI = {
  dark: {
    black: "#1f1f23",
    red: "#f08a8a",
    green: "#8fd1a6",
    yellow: "#e3c07a",
    blue: "#8fb8f6",
    magenta: "#c7aef8",
    cyan: "#8fcfe0",
    white: "#d3d3d8",
    brightBlack: "#8f8f9a",
    brightRed: "#ffa5a0",
    brightGreen: "#a9e4bd",
    brightYellow: "#f2d89b",
    brightBlue: "#adccff",
    brightMagenta: "#dac8ff",
    brightCyan: "#aee4f2",
    brightWhite: "#f7f7f9",
  },
  /**
   * White is a grey here, because programs print it as text. On top of another
   * colour it could not be read, so the least contrast of a light palette is
   * more than 1 and xterm.js makes it lighter there.
   */
  light: {
    black: "#1b1d22",
    red: "#b3261e",
    green: "#17693a",
    yellow: "#7a5a00",
    blue: "#2459b5",
    magenta: "#7a3fb8",
    cyan: "#0f6a80",
    white: "#5b636f",
    brightBlack: "#646c79",
    brightRed: "#c42b1c",
    brightGreen: "#1d7a45",
    brightYellow: "#8a6400",
    brightBlue: "#2a63c4",
    brightMagenta: "#8a45cc",
    brightCyan: "#12728a",
    brightWhite: "#3d424c",
  },
} as const satisfies Record<Palette["scheme"], ITheme>;

/** What xterm.js draws with. `color` gives the value of a colour of the app. */
export const terminalTheme = (
  scheme: Palette["scheme"],
  color: (token: ColorToken) => string,
): ITheme => ({
  ...ANSI[scheme],
  background: color("well"),
  foreground: color("code-plain"),
  cursor: color("ink"),
  cursorAccent: color("well"),
  selectionBackground: color("activity-3"),
  selectionInactiveBackground: color("activity-2"),
  scrollbarSliderBackground: color("well-edge"),
  scrollbarSliderHoverBackground: color("branch"),
  scrollbarSliderActiveBackground: color("branch"),
});
