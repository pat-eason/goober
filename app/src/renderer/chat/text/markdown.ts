// Markdown, as people and models write it in a conversation.
//
// What comes out is a tree of a few kinds, and text.tsx makes elements of them.
// There is no HTML on the way, so nothing has to be taken out of it again: a tag
// in the text is text. It is our own because it has to do what a library for
// documents does not:
//
// - Take a text that is still being written, piece by piece, without reading all
//   of it again for each piece. What is finished stays the same object.
// - Take a limited time for any text. Agents can be talked into writing one that
//   keeps a page busy.
//
// It follows CommonMark for what it knows: paragraphs, headings, lists, quotes,
// code, emphasis, links, and tables. A line break is one, as in a chat. What it
// doesn't know stays as it was written, and no text is ever left out.

import { type Inline, inline } from "./inline.ts";

export type Block =
  | { kind: "paragraph"; inside: readonly Inline[] }
  | { kind: "heading"; level: number; inside: readonly Inline[] }
  | { kind: "rule" }
  /** In pieces, so that a long one is not drawn again for each new line. */
  | { kind: "code"; language: string; pieces: readonly string[] }
  | { kind: "quote"; inside: readonly Block[] }
  | {
      kind: "list";
      /** Undefined without numbers. */
      start: number | undefined;
      items: readonly Entry[];
    }
  | {
      kind: "table";
      align: readonly Align[];
      head: readonly Cell[];
      rows: readonly (readonly Cell[])[];
    };

export interface Entry {
  /** Undefined when it is no box to tick. */
  ticked: boolean | undefined;
  inside: readonly Block[];
}

export type Align = "start" | "center" | "end" | undefined;
export type Cell = readonly Inline[];

/** Lists and quotes in each other. Deeper ones are text. */
const DEEPEST = 8;

/**
 * The longest block that can go on growing, in characters. A longer one is cut
 * and the rest begins a new one, so what is read again for a piece stays short.
 */
export const LONGEST = 8_000;

/** Characters of code in one piece. */
const PIECE = 4_000;

/** A text that can still grow. */
export class Markdown {
  /** What will not change any more. */
  readonly #done: Block[] = [];
  /** The text of what may. */
  #rest = "";
  /** Code whose end has not come. It keeps what it has of the text itself. */
  #code: OpenCode | undefined;
  #ended = false;
  #shown: readonly Block[] = [];
  /** How many characters were looked at, for a test that this stays low. */
  read = 0;

  /** The same objects as before, as far as nothing has changed. */
  get blocks(): readonly Block[] {
    return this.#shown;
  }

  append(piece: string): this {
    this.#rest += piece;
    // Only the end of a line finishes anything, or too long a one.
    if (piece.includes("\n") || this.#rest.length > PIECE)
      while (this.#code ? this.#goOnWithCode(this.#code) : this.#advance());
    this.#show();
    return this;
  }

  /** Nothing comes after this. */
  end(): this {
    this.#ended = true;
    this.#show();
    return this;
  }

  #show(): void {
    const open = this.#code
      ? [this.#code.block(this.#rest, this.#ended)]
      : this.#parse(this.#rest).map(({ block }) => block);
    this.#shown = [...this.#done, ...open];
  }

  #parse(text: string): Found[] {
    this.read += text.length;
    return parse(linesOf(text), 0);
  }

  /** Finish what can be finished. False when there is nothing. */
  #advance(): boolean {
    this.#skipBlank();
    // Only whole lines count. One that is still being written can turn out to
    // be something else.
    const part = this.#rest.slice(0, LONGEST);
    const lines = part.slice(0, part.lastIndexOf("\n") + 1);
    const fence = opening(firstLine(lines));
    if (fence) {
      this.#code = new OpenCode(fence);
      this.#rest = this.#rest.slice(lines.indexOf("\n") + 1);
      return true;
    }
    const found = this.#parse(lines);
    const last = found.at(-1);
    // Whatever comes next can still belong to the last one.
    const end = found.length > 1 && last ? lengthOf(lines, last.line) : 0;
    if (end > 0) {
      for (const { block } of found.slice(0, -1)) this.#done.push(block);
      this.#rest = this.#rest.slice(end);
      return true;
    }
    if (this.#rest.length <= LONGEST) return false;
    const cut = placeToCut(part);
    const text = this.#rest.slice(0, cut);
    for (const { block } of this.#parse(text)) this.#done.push(block);
    this.#rest = this.#rest.slice(cut);
    return true;
  }

  #skipBlank(): void {
    const blank = /^(?:[^\S\n]*\n)+/.exec(this.#rest)?.[0] ?? "";
    this.#rest = this.#rest.slice(blank.length);
  }

  #goOnWithCode(code: OpenCode): boolean {
    const { taken, ended } = code.take(this.#rest);
    this.read += taken;
    this.#rest = this.#rest.slice(taken);
    if (!ended) return false;
    this.#done.push(code.block("", true));
    this.#code = undefined;
    return true;
  }
}

const firstLine = (text: string): string => text.slice(0, text.indexOf("\n"));

/** The length of so many lines from the beginning. */
function lengthOf(text: string, lines: number): number {
  let at = 0;
  for (let line = 0; line < lines; line++) at = text.indexOf("\n", at) + 1;
  return at;
}

/** At a line, a word, or anywhere but in a character made of two halves. */
function placeToCut(text: string): number {
  const at = Math.max(text.lastIndexOf("\n"), text.lastIndexOf(" ")) + 1;
  return at > 0 ? at : wholeLength(text);
}

const wholeLength = (text: string): number =>
  (text.charCodeAt(text.length - 1) & 0xfc00) === 0xd800
    ? text.length - 1
    : text.length;

// Code --------------------------------------------------------------------------

interface Fence {
  mark: string;
  length: number;
  indent: number;
  language: string;
}

/** The fence that a line opens. */
function opening(line: string): Fence | undefined {
  const [, indent = "", run = "", info = ""] =
    /^( {0,3})(`{3,}|~{3,})(.*)$/s.exec(line) ?? [];
  const mark = run.charAt(0);
  if (mark === "" || (mark === "`" && info.includes("`"))) return undefined;
  const language = info.trim().split(/\s/, 1)[0] ?? "";
  return { mark, length: run.length, indent: indent.length, language };
}

function closes({ mark, length }: Fence, line: string): boolean {
  const run = /^ {0,3}(`{3,}|~{3,})\s*$/.exec(line)?.[1] ?? "";
  return run.startsWith(mark) && run.length >= length;
}

class OpenCode {
  readonly #fence: Fence;
  readonly #pieces: string[] = [];
  /** The piece that is not full yet. */
  #last = "";

  constructor(fence: Fence) {
    this.#fence = fence;
  }

  /** Read whole lines, up to the end of the code. */
  take(text: string): { taken: number; ended: boolean } {
    let at = 0;
    for (let end = text.indexOf("\n"); end >= 0; end = text.indexOf("\n", at)) {
      const line = text.slice(at, end);
      at = end + 1;
      if (closes(this.#fence, line)) return { taken: at, ended: true };
      this.#extend(`${this.#setIn(line)}\n`);
    }
    // A line without an end. There are programs that write such files.
    while (text.length - at > PIECE) {
      const length = wholeLength(text.slice(at, at + PIECE));
      this.#extend(text.slice(at, at + length));
      at += length;
    }
    return { taken: at, ended: false };
  }

  #extend(text: string): void {
    this.#last += text;
    if (this.#last.length < PIECE) return;
    this.#pieces.push(this.#last);
    this.#last = "";
  }

  /** Without what the fence itself is set in by, and the half of a line end. */
  #setIn(line: string): string {
    let at = 0;
    while (at < this.#fence.indent && line[at] === " ") at++;
    return line.slice(at, line.endsWith("\r") ? -1 : undefined);
  }

  /** `rest` is the line that is still being written, unless it `ended`. */
  block(rest: string, ended: boolean): Block {
    const { language, mark } = this.#fence;
    // What can become the end of the code is not shown before it is clear.
    const isEnd = ended
      ? closes(this.#fence, rest)
      : rest.trim() !== "" && rest.trim().replaceAll(mark, "") === "";
    const last = this.#last + (isEnd ? "" : this.#setIn(rest));
    const pieces = last === "" ? [...this.#pieces] : [...this.#pieces, last];
    return { kind: "code", language, pieces };
  }
}

// A part that has all of its lines ---------------------------------------------

interface Found {
  block: Block;
  /** The line that it begins at. */
  line: number;
}

interface Next {
  block: Block;
  /** The line after it. */
  next: number;
}

function linesOf(text: string): string[] {
  const lines = text.replaceAll("\r\n", "\n").split("\n");
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

const isBlank = (line: string | undefined): boolean =>
  line === undefined || line.trim() === "";

const HEADING = /^ {0,3}(#{1,6})(?=[ \t]|$)/;
const RULE = /^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$/;
const QUOTE = /^ {0,3}> ?/;
const BULLET = /^( {0,3})([-+*]|\d{1,9}[.)])( +|\t|$)/;

function parse(lines: readonly string[], depth: number): Found[] {
  const found: Found[] = [];
  for (let at = 0; at < lines.length; ) {
    if (isBlank(lines[at])) {
      at++;
      continue;
    }
    const { block, next } = blockAt(lines, at, depth);
    found.push({ block, line: at });
    at = next;
  }
  return found;
}

const blocksOf = (lines: readonly string[], depth: number): Block[] =>
  parse(lines, depth).map(({ block }) => block);

function blockAt(lines: readonly string[], at: number, depth: number): Next {
  const line = lines[at] as string;
  const fence = opening(line);
  if (fence) return codeFrom(lines, at, fence);
  const marks = HEADING.exec(line);
  if (marks) {
    const text = line.slice(marks[0].length).trim();
    const inside = inline(text.replace(/(^|[ \t])#+$/, "").trimEnd());
    const level = marks[1]?.length ?? 1;
    return { block: { kind: "heading", level, inside }, next: at + 1 };
  }
  if (RULE.test(line)) return { block: { kind: "rule" }, next: at + 1 };
  if (depth < DEEPEST) {
    if (QUOTE.test(line)) return quoteFrom(lines, at, depth);
    if (BULLET.test(line)) return listFrom(lines, at, depth);
  }
  return isTable(lines, at)
    ? tableFrom(lines, at)
    : paragraphFrom(lines, at, depth);
}

function codeFrom(lines: readonly string[], at: number, fence: Fence): Next {
  const code = new OpenCode(fence);
  let next = at + 1;
  while (next < lines.length && !closes(fence, lines[next] as string)) next++;
  const text = lines.slice(at + 1, next).map((line) => `${line}\n`);
  code.take(text.join(""));
  return { block: code.block("", true), next: next + 1 };
}

/** Whether a line ends a paragraph that it follows without a blank one. */
function interrupts(
  lines: readonly string[],
  at: number,
  depth: number,
): boolean {
  const line = lines[at] as string;
  if (isBlank(line) || opening(line) || HEADING.test(line) || RULE.test(line))
    return true;
  if (isTable(lines, at)) return true;
  if (depth >= DEEPEST) return false;
  if (QUOTE.test(line)) return true;
  const [, , mark = "", room = ""] = BULLET.exec(line) ?? [];
  // A sentence can go on with a number. Only the first one begins a list.
  return room !== "" && (!/\d/.test(mark) || /^1[.)]/.test(mark));
}

function paragraphFrom(
  lines: readonly string[],
  at: number,
  depth: number,
): Next {
  let next = at + 1;
  while (next < lines.length && !interrupts(lines, next, depth)) next++;
  const text = lines.slice(at, next).map((line) => line.trim());
  const inside = inline(text.join("\n"));
  return { block: { kind: "paragraph", inside }, next };
}

function quoteFrom(lines: readonly string[], at: number, depth: number): Next {
  let next = at;
  while (next < lines.length && QUOTE.test(lines[next] as string)) next++;
  const inside = lines.slice(at, next).map((line) => line.replace(QUOTE, ""));
  const block: Block = { kind: "quote", inside: blocksOf(inside, depth + 1) };
  return { block, next };
}

/** How far a line is set in. A tab counts as four. */
const indentOf = (line: string): number =>
  line.startsWith("\t") ? 4 : line.length - line.trimStart().length;

/** Two lists in a row are told apart by their marks, but not by the number. */
const kindOf = (mark: string): string => mark.replace(/^\d+/, "1");

function listFrom(lines: readonly string[], at: number, depth: number): Next {
  const first = BULLET.exec(lines[at] as string)?.[2] ?? "";
  const items: Entry[] = [];
  let next = at;
  while (next < lines.length) {
    const line = lines[next] as string;
    const found = BULLET.exec(line);
    if (!found || RULE.test(line)) break;
    const [, indent = "", mark = "", room = ""] = found;
    if (kindOf(mark) !== kindOf(first)) break;
    // What belongs to it is set in as far as its text. Text that is far away
    // from its mark was not meant to be set in as far as that.
    const far = room === "\t" || room.length > 4 ? 1 : Math.max(1, room.length);
    const width = indent.length + mark.length + far;
    const entry = entryFrom(lines, next, width, depth);
    items.push(entry.entry);
    next = entry.next;
  }
  const number = /^\d+/.exec(first)?.[0];
  const start = number === undefined ? undefined : Number(number);
  return { block: { kind: "list", start, items }, next };
}

function entryFrom(
  lines: readonly string[],
  at: number,
  width: number,
  depth: number,
): { entry: Entry; next: number } {
  const inside = [(lines[at] as string).slice(width)];
  let next = at + 1;
  while (next < lines.length) {
    const line = lines[next] as string;
    if (isBlank(line)) {
      // It goes on after blank lines when the next one is set in.
      let after = next;
      while (after < lines.length && isBlank(lines[after])) after++;
      const isOver =
        after >= lines.length || indentOf(lines[after] as string) < width;
      if (!isOver) for (let each = next; each < after; each++) inside.push("");
      next = after;
      if (isOver) break;
    } else if (indentOf(line) >= width) {
      inside.push(line.replace(/^\t/, "    ").slice(width));
      next++;
    } else if (
      isBlank(inside.at(-1)) ||
      BULLET.test(line) ||
      interrupts(lines, next, depth)
    ) {
      break;
    } else {
      // The same paragraph, from somebody who did not set it in.
      inside.push(line.trim());
      next++;
    }
  }
  const [box, state] = /^\[([ xX])\] (?=\S)/.exec(inside[0] ?? "") ?? [];
  if (box) inside[0] = inside[0]?.slice(box.length) ?? "";
  const ticked = state === undefined ? undefined : state !== " ";
  return { entry: { ticked, inside: blocksOf(inside, depth + 1) }, next };
}

/** A line with a `|`, and below it one of dashes with as many columns. */
function isTable(lines: readonly string[], at: number): boolean {
  const [line, below] = [lines[at] as string, lines[at + 1]];
  if (!line.includes("|") || !below?.includes("|")) return false;
  if (!/^[ \t|:-]+$/.test(below)) return false;
  const marks = cellsOf(below);
  return (
    marks.length === cellsOf(line).length &&
    marks.every((mark) => /^:?-+:?$/.test(mark))
  );
}

function tableFrom(lines: readonly string[], at: number): Next {
  const head = cellsOf(lines[at] as string);
  const align = cellsOf(lines[at + 1] as string).map((mark): Align => {
    if (mark.endsWith(":")) return mark.startsWith(":") ? "center" : "end";
    return mark.startsWith(":") ? "start" : undefined;
  });
  const rows: Cell[][] = [];
  let next = at + 2;
  for (; next < lines.length; next++) {
    const line = lines[next] as string;
    if (!line.includes("|")) break;
    const cells = cellsOf(line);
    // As many as there are columns. What is too much goes into the last one.
    const more = cells.splice(head.length - 1).join(" | ");
    while (cells.length < head.length - 1) cells.push("");
    rows.push([...cells, more].map((cell) => inline(cell)));
  }
  const cells = head.map((cell) => inline(cell));
  return { block: { kind: "table", align, head: cells, rows }, next };
}

function cellsOf(line: string): string[] {
  const cells: string[] = [];
  let cell = "";
  const text = line.trim().replace(/^\|/, "");
  for (let at = 0; at < text.length; at++) {
    const each = text.charAt(at);
    if (each === "\\" && text[at + 1] === "|") {
      cell += "|";
      at++;
    } else if (each === "|") {
      cells.push(cell.trim());
      cell = "";
    } else {
      cell += each;
    }
  }
  if (cell.trim() !== "" || cells.length === 0) cells.push(cell.trim());
  return cells;
}
