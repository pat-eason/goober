// The font families. Those that come with the app are in assets/fonts, and
// FONTS.json there is the one list of them: a family that is added to it can be
// chosen, and one that is not in it is not offered. scripts/check-fonts.sh says
// what an entry needs, and looks that it is all there.

import { SETTINGS, type SettingValues } from "@goober/protocol";
import BUNDLED from "../../../../assets/fonts/FONTS.json";

type Use = "interface" | "code";

export interface Family {
  /** The name that the engine stores. */
  id: string;
  /** What the user reads. */
  name: string;
  /** For `font-family`, with what to use where it lacks a character. */
  stack: string;
}

const REST: Record<Use, string> = {
  interface: "system-ui, sans-serif",
  code: "ui-monospace, monospace",
};

/** They are in every Mac. Goober uses them by name and never brings a copy. */
const OF_THE_MAC: Record<Use, Family> = {
  interface: { id: "system", name: "Your Mac's font", stack: REST.interface },
  code: { id: "menlo", name: "Menlo", stack: `Menlo, ${REST.code}` },
};

/** In the order of the engine, whose first one is the standard one. */
function familiesFor(
  use: Use,
  ids: readonly string[],
): readonly [Family, ...Family[]] {
  const all = [
    ...BUNDLED.filter((font) => font.use === use).map(({ id, family }) => ({
      id,
      name: family,
      stack: `"${family}", ${REST[use]}`,
    })),
    OF_THE_MAC[use],
  ].sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
  return all as [Family, ...Family[]];
}

export const INTERFACE_FONTS = familiesFor(
  "interface",
  SETTINGS["look.font"].names,
);
export const CODE_FONTS = familiesFor("code", SETTINGS["look.mono"].names);

/** The one that is chosen, or the standard one when the app does not have it. */
export function applyFonts(
  font: SettingValues["look.font"],
  mono: SettingValues["look.mono"],
): void {
  const { style } = document.documentElement;
  style.setProperty("--font-interface", familyOf(INTERFACE_FONTS, font).stack);
  style.setProperty("--font-code", familyOf(CODE_FONTS, mono).stack);
}

export const familyOf = (
  families: readonly [Family, ...Family[]],
  id: string,
): Family => families.find((family) => family.id === id) ?? families[0];

/**
 * Tell the browser about the files. It fetches one when text first needs it, so
 * a family that nobody has chosen costs nothing.
 */
export function addFonts(): void {
  for (const { family, files } of BUNDLED)
    for (const { file, weight } of files)
      document.fonts.add(
        new FontFace(family, `url("/fonts/${file}") format("woff2")`, {
          weight,
          display: "block",
        }),
      );
}
