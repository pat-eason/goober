// A file or a change as rows of text. Lines end at `\n` and nowhere else, as for
// the engine and for git.

import type { DiffHunk } from "@goober/protocol";
import { type Piece, pieces, type Span } from "../../highlight/highlight.ts";
import type { Range } from "./changed-words.ts";

export type Row =
  | {
      kind: "line" | "added" | "removed";
      /** Its number. Of a line that was removed, the one that it had. */
      number: number;
      /** As it is in the file. Show it with `lineOf`. */
      text: string;
      /** The last line of a file that has no line break at its end. */
      isOpen?: true;
    }
  | {
      /** Where lines begin that belong together. */
      kind: "part";
      number: number;
      /** What is around them, such as a function. It is from the file as well. */
      text: string;
    };

/** Characters of one line that are shown. All of a long one would take ages. */
const LINE = 1_000;
/** As wide as a tab is at most. files.css has the same. */
const TAB = 4;

const split = (text: string): string[] => {
  const lines = text.split("\n");
  // What comes after the last line break is no line.
  if (lines.at(-1) === "") lines.pop();
  return lines;
};

export const rowsOfText = (text: string): Row[] =>
  split(text).map((text, at) => ({ kind: "line", number: at + 1, text }));

const KINDS = { context: "line", added: "added", removed: "removed" } as const;

export function rowsOfHunks(hunks: readonly DiffHunk[]): Row[] {
  const rows: Row[] = [];
  for (const { old_start, new_start, new_lines, section, parts } of hunks) {
    const number = new_lines > 0 ? new_start : old_start;
    rows.push({ kind: "part", number, text: section });
    let [before, now] = [old_start, new_start];
    for (const { kind, text } of parts) {
      const lines = split(text);
      for (const [at, line] of lines.entries()) {
        const isOpen = at === lines.length - 1 && !text.endsWith("\n");
        rows.push({
          kind: KINDS[kind],
          number: kind === "removed" ? before : now,
          text: line,
          ...(isOpen && { isOpen }),
        });
        if (kind !== "added") before++;
        if (kind !== "removed") now++;
      }
    }
  }
  return rows;
}

export interface Shown extends Piece {
  /** It is one of the words that have changed. */
  isChanged: boolean;
}

/**
 * A line as it is shown, in pieces of one colour each and with hidden characters
 * written out, and how many characters of it are left out.
 */
export function lineOf(
  text: string,
  spans: readonly Span[] = [],
  changed: readonly Range[] = [],
): [shown: Shown[], left: number] {
  if (text.length <= LINE) return [shownOf(text, spans, changed), 0];
  // Not in the middle of a character that is made of two halves.
  const isHalf = (text.charCodeAt(LINE - 1) & 0xfc00) === 0xd800;
  const end = isHalf ? LINE - 1 : LINE;
  return [shownOf(text.slice(0, end), spans, changed), text.length - end];
}

function shownOf(
  text: string,
  spans: readonly Span[],
  changed: readonly Range[],
): Shown[] {
  const shown: Shown[] = [];
  let from = 0;
  const upTo = (to: number, isChanged: boolean) => {
    const its = spans
      .filter(({ start, end }) => start < to && end > from)
      .map((it) => ({ ...it, start: it.start - from, end: it.end - from }));
    for (const it of pieces(text.slice(from, to), its, "\t"))
      shown.push({
        ...it,
        isChanged,
        text: it.isHidden ? `<${it.text}>` : it.text,
      });
    from = to;
  };
  for (const { start, end } of changed) {
    upTo(start, false);
    upTo(end, true);
  }
  upTo(text.length, false);
  return shown;
}

/** Characters in the longest row, as far as it is shown. Never too few. */
export function widthOf(rows: readonly Row[]): number {
  let most = 0;
  for (const { text } of rows) {
    if (text.length * TAB <= most) continue;
    const line = text.slice(0, LINE);
    most = Math.max(
      most,
      line.length + (TAB - 1) * (line.split("\t").length - 1),
    );
  }
  return most;
}
