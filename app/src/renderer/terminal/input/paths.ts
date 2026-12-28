// The files that a program names in what it prints, such as `src/pay.ts:12`. This
// only says what can be one. Whether there is such a file is the engine's to say,
// and until it has, it is text like any other.

import { HIDDEN_CLASS } from "../../shell/hidden.ts";

export interface PrintedPath {
  /** As it was printed, from the program's folder or from the top of the drive. */
  path: string;
  /** The line that was named with it. */
  line: number | undefined;
  /** Where it is in the text, with its line. */
  at: number;
  length: number;
}

/** As long as the engine takes it. */
const MAX_PATH = 1_024;
/** What can stand around one, such as its brackets and its line. */
const ROOM = 64;
/** A text with more than this is no list of files that somebody points at. */
const MOST = 64;

const WORD = new RegExp(`[^\\s"'\`<>|=\\p{Cc}${HIDDEN_CLASS}]+`, "gu");

/** `:12`, `:12:5`, `:12-20`, `(12,5)` and `#L12` behind a path, and what ends it. */
const PLACE =
  /^(?<path>.*?)(?<place>:(?<a>\d+)(?:[:-]\d+)?|\((?<b>\d+)(?:,\d+)?\)|#L(?<c>\d+)(?:-L?\d+)?)?[.,;:!?…)\]}*]*$/u;

/** What stands before one: a bracket, `Read(` of a coding tool, or its scheme. */
const BEFORE = /^(?:[([{*]+|[A-Za-z]+\(|file:\/\/(?=\/))+/;

export function findPaths(text: string): PrintedPath[] {
  const found: PrintedPath[] = [];
  for (const { 0: word, index } of text.matchAll(WORD)) {
    if (found.length === MOST) break;
    // A program can print anything, and to look at a long word takes much longer.
    if (word.length > MAX_PATH + ROOM) continue;
    const before = BEFORE.exec(word)?.[0].length ?? 0;
    const groups = PLACE.exec(word.slice(before))?.groups;
    const { path = "", place = "", a, b, c } = groups ?? {};
    const number = a ?? b ?? c;
    const line = number === undefined ? undefined : Number(number);
    if (!isPath(path, line !== undefined)) continue;
    const length = path.length + place.length;
    found.push({ path, line, at: index + before, length });
  }
  return found;
}

/** A word with a dot in it is one, and one with a line. The rest needs a folder. */
function isPath(path: string, hasLine: boolean): boolean {
  if (path.length > MAX_PATH || path.includes("://")) return false;
  if (/^[\d.,/-]*$/.test(path)) return false;
  return path.includes("/") || hasLine || /\.[A-Za-z]\w*$/.test(path);
}
