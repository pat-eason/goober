// What a folder and a branch will be called, to show while a name is typed. The
// engine decides it (`folder_name` in goober-worktree), and this follows the
// same rules. Where it is not sure, it says nothing.

/** The longest name of a folder. */
const LONGEST = 48;

const ACCENTS: Record<string, string> = {
  ä: "ae",
  æ: "ae",
  ö: "oe",
  ø: "oe",
  œ: "oe",
  ü: "ue",
  ß: "ss",
};

/** Those whose accent simply goes. */
const PLAIN = /^[àáâãåçèéêëìíîïñòóôõùúûýÿ]$/;

const plain = (letter: string): string => {
  const small = letter.toLowerCase();
  if (small in ACCENTS) return ACCENTS[small] ?? "";
  if (PLAIN.test(small)) return small.normalize("NFD").charAt(0);
  return /^[a-z0-9_]$/.test(small) ? small : "-";
};

/**
 * - `undefined`: a folder cannot be named after it.
 * - An empty text: it has letters, but none that a folder gets. The engine makes
 *   a name up.
 */
export function folderName(name: string): string | undefined {
  const text = name.trim();
  if (
    text.startsWith("-") ||
    text.includes("--") ||
    !/[\p{Alphabetic}\p{N}]/u.test(text)
  )
    return undefined;
  return [...text.replace(/\p{Mn}/gu, "")]
    .map(plain)
    .join("")
    .replace(/-+/g, "-")
    .replace(/^[-_]+/, "")
    .slice(0, LONGEST)
    .replace(/[-_]+$/, "");
}

/** Without its last word, and one word without its last letter. */
function shorter(name: string): string {
  const at = name.lastIndexOf(" ");
  return at > 0 ? name.slice(0, at).trimEnd() : [...name].slice(0, -1).join("");
}

/**
 * The name with a number after it. The end of a long one doesn't get into the folder,
 * and with it the number wouldn't: such a name gets shorter until it does.
 */
function numbered(name: string, number: number): string {
  for (let short = name.trimEnd(); short !== ""; short = shorter(short)) {
    const its = `${short} ${number}`;
    if (folderName(its)?.endsWith(`-${number}`)) return its;
  }
  // None of its letters is one that a folder gets.
  return `${name} ${number}`;
}

/** So many numbers are tried. The window stands still meanwhile. */
const TRIES = 1_000;

/**
 * A name to suggest: this one, or the first with a number that is free. Empty
 * when nothing can be called this, so that the user finds a name.
 */
export function freeName(
  name: string,
  isFree: (name: string) => boolean,
): string {
  if (folderName(name) === undefined) return "";
  if (isFree(name)) return name;
  for (let next = 2; next < TRIES; next += 1) {
    const its = numbered(name, next);
    if (isFree(its)) return its;
  }
  return "";
}

/** The most characters in the name of a project. The engine has the same number. */
export const LONGEST_NAME = 100;

/** What the engine puts before the name of a branch that nobody has named. */
export const USUAL_PREFIX = "goober/";
