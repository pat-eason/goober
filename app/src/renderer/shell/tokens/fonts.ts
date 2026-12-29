// The font families. Those that come with the app are in assets/fonts, and
// FONTS.json there is the one list of them: a family that is added to it can be
// chosen, and one that is not in it is not offered. scripts/check-fonts.sh says
// what an entry needs, and looks that it is all there.

import { SETTINGS, type SettingValues } from "@goober/protocol";
import BUNDLED from "../../../../assets/fonts/FONTS.json" with { type: "json" };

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

/** What the engine writes before the name of one that Goober does not bring. */
const OF_MAC = "mac:";

export type FontId = SettingValues[
  | "look.font"
  | "look.reading_font"
  | "look.mono"];

export type Families = readonly [Family, ...Family[]];

/** In the order of the engine, whose first one is the standard one. */
function familiesFor(use: Use, ids: readonly string[], ...more: Family[]) {
  const all = [
    ...more,
    ...BUNDLED.filter((font) => font.use === use).map(({ id, family }) => ({
      id,
      name: family,
      stack: `"${family}", ${REST[use]}`,
    })),
    OF_THE_MAC[use],
  ].sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
  return all as unknown as Families;
}

export const INTERFACE_FONTS = familiesFor(
  "interface",
  SETTINGS["look.font"].names,
);
export const READING_FONTS = familiesFor(
  "interface",
  SETTINGS["look.reading_font"].names,
  {
    id: "interface",
    name: "Same as the interface",
    stack: "var(--font-interface)",
  },
);
export const CODE_FONTS = familiesFor("code", SETTINGS["look.mono"].names);

/** Those that are chosen, or the standard ones when the app does not have them. */
export function applyFonts(
  look: Pick<SettingValues, "look.font" | "look.reading_font" | "look.mono">,
): void {
  const { style } = document.documentElement;
  const put = (token: string, families: Families, id: string) =>
    style.setProperty(token, familyOf(families, id).stack);
  put("--font-interface", INTERFACE_FONTS, look["look.font"]);
  put("--font-reading", READING_FONTS, look["look.reading_font"]);
  put("--font-code", CODE_FONTS, look["look.mono"]);
}

export const familyOf = (families: Families, id: string): Family =>
  families.find((family) => family.id === id) ??
  ofMac(families, id) ??
  families[0];

/** A family of this Mac, by the name that the Mac has for it. */
export const macFont = (name: string): FontId => `${OF_MAC}${name}`;

/** Undefined for one that Goober brings along or that every Mac has. */
export const nameOnMac = (id: string): string | undefined =>
  id.startsWith(OF_MAC) ? id.slice(OF_MAC.length) : undefined;

/** Where it is not installed, the standard one comes next. */
function ofMac(families: Families, id: string): Family | undefined {
  const name = nameOnMac(id);
  // The engine takes no name with these. They would end the text in the style.
  if (name === undefined || /["\\\n]/.test(name)) return undefined;
  return { id, name, stack: `"${name}", ${families[0].stack}` };
}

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
