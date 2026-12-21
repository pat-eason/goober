// Every palette, by the name that the engine stores.

import type { PaletteColors, SettingValues } from "@goober/protocol";
import { charcoal } from "../../shell/tokens/charcoal.ts";
import type { Palette } from "../../shell/tokens/palette.ts";
import { fill } from "./fill.ts";
import { highContrast } from "./high-contrast.ts";
import { paper } from "./paper.ts";

export type PaletteName = SettingValues["look.palette"];

export const midnight = fill(
  { name: "midnight", leastContrast: 1 },
  {
    ground: "#0b1020",
    panel: "#131a2e",
    card: "#1a2138",
    raised: "#24325a",
    edge: "#26335a",
    ink: "#e8ecf8",
    ink_soft: "#9eabca",
    track: "#7fb2ff",
    waiting: "#ffc65c",
  },
);

export const spruce = fill(
  { name: "spruce", leastContrast: 1 },
  {
    ground: "#1b2729",
    panel: "#223134",
    card: "#293a3d",
    raised: "#35474b",
    edge: "#3a4d51",
    ink: "#e9efed",
    ink_soft: "#b4c3c3",
    track: "#86cbdc",
    waiting: "#ffc65c",
  },
);

export const plum = fill(
  { name: "plum", leastContrast: 1 },
  {
    ground: "#17111c",
    panel: "#221a2a",
    card: "#2a2133",
    raised: "#3a2b47",
    edge: "#3d2f4a",
    ink: "#f2ecf5",
    ink_soft: "#b9a9c5",
    track: "#c6a8f7",
    waiting: "#ffcb6b",
  },
);

/** The one that the user makes. The engine has worked out these colours. */
export const ownPalette = (colors: PaletteColors): Palette =>
  // Nobody knows what programs would look like on it, so their colours give way.
  fill({ name: "own", leastContrast: 4.5 }, colors);

/** Those that are the same for everybody. */
export const PALETTES = {
  charcoal,
  midnight,
  spruce,
  plum,
  paper,
  high_contrast: highContrast,
} as const satisfies Record<Exclude<PaletteName, "own">, Palette>;

export const PALETTE_NAMES: Record<PaletteName, string> = {
  charcoal: "Charcoal",
  midnight: "Midnight",
  spruce: "Spruce",
  plum: "Plum",
  paper: "Paper",
  high_contrast: "High contrast",
  own: "Your own",
};
