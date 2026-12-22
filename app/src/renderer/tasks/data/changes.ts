// What is different between two texts, word by word, to mark it in both of them.

export interface Piece {
  text: string;
  /** Only in this one of the two. */
  isOther: boolean;
}

export interface Compared {
  before: readonly Piece[];
  after: readonly Piece[];
}

/** Also where there are no spaces between words: some writing has none. */
const segments = new Intl.Segmenter("en", { granularity: "word" });

/** More than two texts of the greatest length need, with every word another. */
const MOST = 6_000_000;

/** A text in its parts, and which of these are more than a space. */
function read(text: string) {
  const all = [...segments.segment(text)].map(({ segment }) => segment);
  const words = all.flatMap((part, at) => (part.trim() === "" ? [] : [at]));
  return { all, words, same: new Set<number>() };
}
type Read = ReturnType<typeof read>;

/**
 * One after the other as long as they are of one kind. A space belongs to what is
 * different only when both sides of it do.
 */
function piecesOf({ all, same }: Read): Piece[] {
  const pieces: Piece[] = [];
  const isWord = (at: number) => all[at]?.trim() !== "";
  const isOther = (at: number): boolean => {
    if (isWord(at)) return !same.has(at);
    const [before, after] = [at - 1, at + 1].map(
      (at) => at < 0 || at >= all.length || (isWord(at) && !same.has(at)),
    );
    return all.length > 1 && before === true && after === true;
  };
  for (const [at, text] of all.entries()) {
    const other = isOther(at);
    const last = pieces.at(-1);
    if (last?.isOther === other) last.text += text;
    else pieces.push({ text, isOther: other });
  }
  return pieces;
}

/**
 * The longest row of words that both have, in the same order. The rest is
 * different.
 */
export function compare(before: string, after: string): Compared {
  const [a, b] = [read(before), read(after)];
  const isSame = (row: number, column: number) =>
    a.all[a.words[row] ?? -1] === b.all[b.words[column] ?? -1];
  const keep = (row: number, column: number) => {
    a.same.add(a.words[row] ?? -1);
    b.same.add(b.words[column] ?? -1);
  };
  const [rows, columns] = [a.words.length, b.words.length];
  const width = columns + 1;
  if ((rows + 1) * width <= MOST) {
    // How many words the two still have in common from there on.
    const left = new Uint16Array((rows + 1) * width);
    const at = (row: number, column: number) => left[row * width + column] ?? 0;
    for (let row = rows - 1; row >= 0; row--)
      for (let column = columns - 1; column >= 0; column--)
        left[row * width + column] = isSame(row, column)
          ? at(row + 1, column + 1) + 1
          : Math.max(at(row + 1, column), at(row, column + 1));
    let [row, column] = [0, 0];
    while (row < rows && column < columns) {
      if (isSame(row, column)) keep(row++, column++);
      else if (at(row + 1, column) >= at(row, column + 1)) row++;
      else column++;
    }
  }
  return { before: piecesOf(a), after: piecesOf(b) };
}
