// The fonts of this Mac. The browser gives their names to our own page when the
// user has just clicked something, see main/hardening.ts. They stay in the page:
// nobody else hears which fonts somebody has.

import { HIDDEN_CLASS } from "../hidden.ts";

declare global {
  interface Window {
    queryLocalFonts?: () => Promise<{ family: string }[]>;
  }
}

/** They have pictures or patterns where the letters should be. */
const NO_LETTERS =
  /^(Apple (Braille|Color Emoji|Symbols)|Bodoni Ornaments|LastResort|Symbol|Webdings|Wingdings.*|Zapf Dingbats|Noto Color Emoji)$/i;

/** The engine takes no name with one of these. */
const NO_NAME = new RegExp(`["\\\\\\p{Cc}${HIDDEN_CLASS}]`, "u");

let names: Promise<readonly string[]> | undefined;

/** Those that can be read, in the order of the alphabet. Asked for once. */
export function fontsOfMac(): Promise<readonly string[]> {
  names ??= ask().catch((error) => {
    // Another click can do better.
    names = undefined;
    throw error;
  });
  return names;
}

async function ask(): Promise<readonly string[]> {
  if (window.queryLocalFonts === undefined) return [];
  const faces = await window.queryLocalFonts();
  return familiesIn(faces.map(({ family }) => family));
}

/** A family has a face for each weight, and macOS hides some of its own. */
export function familiesIn(names: readonly string[]): string[] {
  const good = names.filter(
    (name) =>
      name !== "" &&
      name.length <= 100 &&
      !name.startsWith(".") &&
      !NO_NAME.test(name) &&
      !NO_LETTERS.test(name),
  );
  return [...new Set(good)].sort((a, b) =>
    a.localeCompare(b, "en", { sensitivity: "base", numeric: true }),
  );
}

// Measuring --------------------------------------------------------------------------

let pen: CanvasRenderingContext2D | null | undefined;

function widthOf(text: string, family: string): number {
  pen ??= document.createElement("canvas").getContext("2d");
  if (!pen) return 0;
  pen.font = `32px ${family}`;
  return pen.measureText(text).width;
}

const LETTERS = "mmmwwwlliiii0123 The quick brown fox";
const isThere = new Map<string, boolean>();

/** Whether this Mac has it: text in it is not as wide as in what comes instead. */
export function isOnMac(name: string): boolean {
  let is = isThere.get(name);
  if (is === undefined) {
    is = ["monospace", "serif"].some(
      (rest) =>
        widthOf(LETTERS, `"${name}", ${rest}`) !== widthOf(LETTERS, rest),
    );
    isThere.set(name, is);
  }
  return is;
}

/** Whether every letter is as wide as the others, as a terminal needs it. */
function isEven(name: string): boolean {
  const [first, ...rest] = ["i", "W", "m", "0", ".", "{"].map((letter) =>
    widthOf(letter.repeat(8), `"${name}"`),
  );
  return rest.every((width) => Math.abs(width - (first ?? 0)) < 0.5);
}

const SLICE_MS = 8;
let even: Promise<readonly string[]> | undefined;

/** Those that code and terminals can have. Takes its time and lets others work. */
export function evenFontsOfMac(): Promise<readonly string[]> {
  even ??= (async () => {
    const found: string[] = [];
    let since = performance.now();
    for (const name of await fontsOfMac()) {
      if (isEven(name)) found.push(name);
      if (performance.now() - since < SLICE_MS) continue;
      await new Promise((go) => setTimeout(go));
      since = performance.now();
    }
    return found;
  })().catch((error) => {
    even = undefined;
    throw error;
  });
  return even;
}
