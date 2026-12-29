// What is different in a plan document since the user has read it, as the lines to show
// and as what has to have been on the screen of them. The engine has compared the two
// versions, and nothing is compared here.
//
// Whoever has read a plan reads only these before it goes to a coding tool. So they
// count like the parts of the text do: each has an end, and it goes by what it says.

import type { PlanDocumentChanges, PlanDocumentPart } from "@goober/protocol";
import { inPieces, LONG, linesInPart, linesOf } from "./pieces.ts";

export interface NewLine {
  /** `line`: it is as it was, and around the others so that somebody finds the place. */
  kind: "line" | "added" | "removed";
  /** Together they are the line. */
  parts: readonly { text: string; end?: string }[];
}

/** So many that are the same are there before the others and after them. */
const AROUND = 2;

const nameOf = (id: string, kind: string, text: string): string =>
  JSON.stringify([id, kind, text]);

const bare = (line: string): string => line.replace(/\n$/, "");

/** The lines of the newest version, from the text that a coding tool gets. */
export const bodyOf = (said: string): string[] =>
  // Before them there is the title, and an empty line.
  linesOf(said).slice(2).map(bare);

/** In boxes, with something left out between two of them. */
export function newLines(
  { document: { id }, changes }: PlanDocumentChanges,
  now: readonly string[],
): NewLine[][] {
  const textOf = (parts: readonly PlanDocumentPart[]) =>
    parts.flatMap(({ text }) => linesOf(text));
  const each = linesInPart(
    changes.reduce(
      (sum, { gone, new: added }) =>
        sum + textOf(gone).length + textOf(added).length,
      0,
    ),
  );
  const boxes: NewLine[][] = [];
  /** Up to here the lines are in a box. */
  let shown = 0;
  const same = (from: number, to: number) => {
    for (const text of now.slice(from, to))
      boxes.at(-1)?.push({ kind: "line", parts: [{ text }] });
    shown = Math.max(shown, to);
  };
  changes.forEach(({ after_line: after, gone, new: added }, at) => {
    const from = Math.max(shown, after - AROUND);
    if (at === 0 || from > shown) boxes.push([]);
    same(from, after);
    boxes.at(-1)?.push(...inParts(id, "removed", textOf(gone), each));
    const news = textOf(added);
    boxes.at(-1)?.push(...inParts(id, "added", news, each));
    const end = after + news.length;
    shown = end;
    same(end, Math.min(end + AROUND, changes[at + 1]?.after_line ?? end + 2));
  });
  return boxes.map(withoutEdges);
}

function inParts(
  id: string,
  kind: "added" | "removed",
  lines: readonly string[],
  each: number,
): NewLine[] {
  let since = "";
  let count = 0;
  return lines.map((line, at) => {
    const pieces = inPieces(bare(line));
    count += 1;
    return {
      kind,
      parts: pieces.map((text, nth) => {
        since += text;
        const isLast = nth === pieces.length - 1;
        const isEnd =
          since.length >= LONG ||
          (isLast && (count >= each || at === lines.length - 1));
        if (isLast) since += "\n";
        if (!isEnd) return { text };
        const end = nameOf(id, kind, since);
        since = "";
        count = 0;
        return { text, end };
      }),
    };
  });
}

/** An empty line around them tells nobody where they are. */
function withoutEdges(lines: readonly NewLine[]): NewLine[] {
  const says = ({ kind, parts }: NewLine) =>
    kind !== "line" || parts.some(({ text }) => text.trim() !== "");
  return lines.slice(lines.findIndex(says), lines.findLastIndex(says) + 1);
}

/** That the page says which version it is, and what whoever wrote it had read. */
export const factsOf = ({
  document: { id, version, marks },
}: PlanDocumentChanges): string => JSON.stringify([id, version, marks]);

/** All of these lines that has to have been on the screen. */
export const endsOf = (boxes: readonly (readonly NewLine[])[]): string[] =>
  boxes.flat().flatMap(({ parts }) => parts.flatMap(({ end }) => end ?? []));
