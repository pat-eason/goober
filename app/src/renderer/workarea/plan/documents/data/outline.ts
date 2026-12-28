// Where things are in the text of a document: its headings, and the line that each
// part of what is read begins at in what is written.

import { textOf } from "../../../../chat/text/inline.ts";
import { type Block, Markdown } from "../../../../chat/text/markdown.ts";

export const blocksOf = (text: string): readonly Block[] =>
  new Markdown().append(text).end().blocks;

export interface Head {
  /** Which part of the text it is. */
  at: number;
  /** 0 for the uppermost that there are. */
  depth: number;
  words: string;
}

/** With fewer the headings are seen at a glance. */
const FEW = 4;

/** Empty for a text that needs no list of them. */
export function headsOf(blocks: readonly Block[]): readonly Head[] {
  const heads = blocks.flatMap((block, at) =>
    block.kind === "heading"
      ? [{ at, level: block.level, words: textOf(block.inside).trim() }]
      : [],
  );
  const shown = heads.filter(({ words }) => words !== "");
  if (shown.length < FEW) return [];
  // Some begin with a second level, and a gap in between says nothing.
  const levels = [...new Set(shown.map(({ level }) => level))].sort();
  return shown.map(({ level, ...head }) => ({
    ...head,
    depth: levels.indexOf(level),
  }));
}

/**
 * The line that each part begins at, counted from 0. It is found by reading the
 * text line by line, as it is read while an agent writes it.
 */
export function linesOfBlocks(text: string): readonly number[] {
  const found: number[] = [];
  const markdown = new Markdown();
  const lines = text.split("\n");
  lines.forEach((line, at) => {
    markdown.append(at + 1 < lines.length ? `${line}\n` : line);
    while (found.length < markdown.blocks.length) found.push(at);
  });
  return found;
}

/** Where a line begins, in characters. */
export function placeOfLine(text: string, line: number): number {
  let place = 0;
  for (let at = 0; at < line; at += 1) {
    const end = text.indexOf("\n", place);
    if (end < 0) return text.length;
    place = end + 1;
  }
  return place;
}
