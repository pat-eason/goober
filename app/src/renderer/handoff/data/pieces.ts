// The text that a coding tool gets, in the pieces that it is drawn in. The engine
// makes that text, and the app adds nothing and leaves nothing out: together the
// pieces are the text again, to the letter.
//
// What people and agents wrote stands between two fences. A fence is longer than
// any run of its character in what it holds, so the next line that is exactly the
// same ends it.
//
// The text tells the tool that the user has read it. So each piece is in parts
// that are small enough for a screen, and each part has to have been on one: see
// reads.ts.

export interface Piece {
  /** Together they are the text of the piece. */
  parts: readonly string[];
  /** Somebody wrote it. The rest are fixed lines of Goober's. */
  isSaid: boolean;
  /**
   * The user has read it before this page: one of the tasks, which they confirmed, or
   * a plan document that they marked as read. What is new in that is a thing of its
   * own: see new-lines.ts.
   */
  isConfirmed: boolean;
  /** The plan document that it was asked for. */
  isDocument: boolean;
}

const FENCE = /^`{3,}$/;

/** How Goober begins a task. Its own lines are the only ones that are asked. */
const TASK = /(^|\n)Task \d+ of \d+ \(id \S+\)\n`{3,}\n$/;

/** How it begins a plan document, with tasks after it and without any. */
const DOCUMENT =
  /(^|\n)(Brief|This is what the user wants done): a plan document, version \d+\. [^\n]*\n`{3,}\n$/;

/**
 * `tasks`: so many are in it, and they come last. `document`: there is one in it, and
 * all of it is new to the user, or they have read it before.
 */
export function piecesOf(
  text: string,
  tasks = 0,
  document?: "new" | "read",
): Piece[] {
  const all: { text: string; isSaid: boolean }[] = [];
  const add = (line: string, isSaid: boolean) => {
    const last = all.at(-1);
    if (last?.isSaid === isSaid) last.text += line;
    else all.push({ text: line, isSaid });
  };
  const lines = linesOf(text);
  let fence: string | undefined;
  for (const line of lines) {
    const bare = line.replace(/\n$/, "");
    if (fence === undefined) {
      if (FENCE.test(bare)) fence = bare;
      add(line, false);
    } else if (bare === fence) {
      fence = undefined;
      add(line, false);
    } else add(line, true);
  }
  const last = new Set(
    tasks > 0 ? all.filter(({ isSaid }) => isSaid).slice(-tasks) : [],
  );
  const each = linesInPart(lines.length);
  const begins = (how: RegExp, at: number) =>
    all[at]?.isSaid === true && how.test(all[at - 1]?.text ?? "");
  const itsDocument =
    document === undefined
      ? -1
      : all.findIndex((_, at) => begins(DOCUMENT, at));
  return all.map((piece, at) => ({
    parts: partsOf(piece.text, each),
    isSaid: piece.isSaid,
    isConfirmed:
      (last.has(piece) && begins(TASK, at)) ||
      (at === itsDocument && document === "read"),
    isDocument: at === itsDocument,
  }));
}

/** How many lines are in one part at the most, for so many of them. */
export const linesInPart = (lines: number): number =>
  Math.max(LINES, Math.ceil(lines / MOST));

/** Each with its end, so that nothing has to be put back. */
export const linesOf = (text: string): string[] =>
  text.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** So many lines are in one part at the most, and never two paragraphs. */
const LINES = 6;
/** A longer line is in several parts, or a small window could not show one. */
export const LONG = 400;
/** When there would be many more parts than this, each has more lines. */
const MOST = 1_000;

/** Up to a space, if there is one. */
const SOME = new RegExp(`.{1,${LONG}}(?:\\s|$)|.{1,${LONG}}`, "gsu");

/** A line in pieces that are small enough, and most lines in one. */
export const inPieces = (line: string): readonly string[] =>
  line.length > LONG ? (line.match(SOME) ?? []) : [line];

/**
 * The parts go by what they say and not by where they are. So after a change
 * somewhere in the text, most of them are the same as before.
 */
function partsOf(text: string, each: number): string[] {
  const parts: string[] = [];
  let part = "";
  let count = 0;
  const end = () => {
    if (part !== "") parts.push(part);
    part = "";
    count = 0;
  };
  for (const line of linesOf(text)) {
    for (const some of inPieces(line)) {
      part += some;
      if (part.length >= LONG) end();
    }
    count += 1;
    if (count >= each || (line === "\n" && each === LINES)) end();
  }
  end();
  return parts;
}
