// The colours that a program in a terminal can call by a number. Each of them
// can be read on the ground of a terminal. Black cannot, and has to stay dark,
// because programs print it on top of the others.

import type { ITheme } from "@xterm/xterm";
import type { ColorToken } from "../../shell/tokens/palette.ts";

/** For palettes with a dark ground. */
export const ANSI = {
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
} as const satisfies ITheme;

/** What xterm.js draws with. `color` gives the value of a colour of the app. */
export const terminalTheme = (
  color: (token: ColorToken) => string,
): ITheme => ({
  ...ANSI,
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
