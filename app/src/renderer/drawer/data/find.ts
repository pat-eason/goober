// Looking for a text in all files of a folder. The engine looks, and the page keeps
// what was typed and what was found, in memory and by folder: whoever comes back
// from a file goes on with the next line.
//
// The list doesn't change by itself while somebody goes through it. When something
// has changed in the folder since, it says so.

import type { FoundLine, FoundLines, MarkedText } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { listen } from "../../nav/data/workspace.ts";
import { Latest, type Outcome } from "../../search/data/latest.ts";
import { call } from "../../shell/engine.ts";

/** Milliseconds after a key until it is looked for. Another key can follow. */
const PAUSE = 150;
/** Milliseconds until it counts as slow. */
const SLOW = 400;
/** Characters of a line before the text. The list is narrow. */
const BEFORE = 24;

export interface Finding {
  /** As it is typed. */
  text: string;
  /** What was found last, and for which text. */
  answer: { text: string; found: FoundLines } | undefined;
  /** Why there is no answer to what was asked last. */
  problem: unknown;
  isSlow: boolean;
  /** Something in the folder has changed since the answer. */
  isOld: boolean;
  /** The files whose lines are put away. */
  closed: ReadonlySet<string>;
  /** The key of the row that the keys are about. */
  current: string | undefined;
}

const NOTHING: Finding = {
  text: "",
  answer: undefined,
  problem: undefined,
  isSlow: false,
  isOld: false,
  closed: new Set(),
  current: undefined,
};

/** Whether there is something to look for. */
export const isAsked = ({ text }: Pick<Finding, "text">): boolean =>
  text.trim() !== "";

export class Finder {
  readonly #latest: Latest<string, FoundLines>;
  readonly #listeners = new Set<() => void>();
  #seen = NOTHING;
  #pause: ReturnType<typeof setTimeout> | undefined;
  #slow: ReturnType<typeof setTimeout> | undefined;

  constructor(ask: (text: string) => Promise<FoundLines>) {
    this.#latest = new Latest(ask, (text, outcome, isNewest) => {
      if (isNewest) this.#hear(text, outcome);
    });
  }

  readonly seen = (): Finding => this.#seen;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  get isWatched(): boolean {
    return this.#listeners.size > 0;
  }

  type(text: string): void {
    clearTimeout(this.#pause);
    if (!isAsked({ text })) {
      this.#latest.forget();
      clearTimeout(this.#slow);
      this.#set({ ...NOTHING, text });
      return;
    }
    this.#set({ text });
    this.#pause = setTimeout(() => this.#ask(), PAUSE);
  }

  /** The user wants to know it now, or comes back to it after a while. */
  again(): void {
    if (isAsked(this.#seen)) this.#ask();
  }

  /** Something has changed in the folder. */
  refresh(): void {
    const { answer, isOld } = this.#seen;
    if (answer !== undefined && !isOld) this.#set({ isOld: true });
  }

  /** Nobody knows of a change, so there is nothing to say. */
  makeSure(): void {}

  go(current: string): void {
    this.#set({ current });
  }

  close(path: string, isClosed: boolean): void {
    const closed = new Set(this.#seen.closed);
    if (isClosed) closed.add(path);
    else closed.delete(path);
    this.#set({ closed });
  }

  #ask(): void {
    clearTimeout(this.#pause);
    clearTimeout(this.#slow);
    this.#slow = setTimeout(() => this.#set({ isSlow: true }), SLOW);
    // What changes from now on may not be in the answer.
    this.#set({ isOld: false });
    this.#latest.ask(this.#seen.text);
  }

  #hear(text: string, outcome: Outcome<FoundLines>): void {
    clearTimeout(this.#slow);
    if ("error" in outcome) {
      this.#set({
        answer: undefined,
        problem: outcome.error,
        isSlow: false,
        isOld: false,
      });
      return;
    }
    const isSame = this.#seen.answer?.text === text;
    this.#set({
      answer: { text, found: outcome.answer },
      problem: undefined,
      isSlow: false,
      // With other lines the list begins at its top.
      ...(!isSame && { closed: NOTHING.closed, current: undefined }),
    });
  }

  #set(change: Partial<Finding>): void {
    this.#seen = { ...this.#seen, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}

const finders = new Map<string, Finder>();

/**
 * What was found in a project does not outlive it in the page. Which folders it had
 * can be unknown by then, so all are forgotten that are not on the screen.
 */
const ENDS = ["project.closed", "project.purged"];
listen((message) => {
  if (message.push !== "event" || !ENDS.includes(message.kind)) return;
  for (const [folder, finder] of finders)
    if (!finder.isWatched) finders.delete(folder);
});

export function finderOf(folder: string): Finder {
  const finder =
    finders.get(folder) ??
    new Finder((text) => call("files.search", { workspace_id: folder, text }));
  finders.set(folder, finder);
  return finder;
}

export const useFinding = ({ watch, seen }: Finder): Finding =>
  useSyncExternalStore(watch, seen, seen);

// The keyboard ----------------------------------------------------------------------

/** How long somebody waits for the field. After that they do something else. */
const WAITS_MS = 5_000;
let wanted: { folder: string; until: number } | undefined;
const waiting = new Set<() => void>();

/**
 * The user wants to look for something in this folder, and this `text` if there is
 * one. Whoever shows its drawer opens it on the field, which gets the keyboard.
 */
export function wantFind(folder: string, text?: string): void {
  if (text !== undefined) finderOf(folder).type(text);
  wanted = { folder, until: performance.now() + WAITS_MS };
  for (const listener of [...waiting]) listener();
}

export const isFindWanted = (folder: string): boolean =>
  wanted?.folder === folder && performance.now() < wanted.until;

/** Whether the field gets the keyboard. It is said once. */
export function takeFind(folder: string): boolean {
  const isWanted = isFindWanted(folder);
  if (isWanted) wanted = undefined;
  return isWanted;
}

export function onFind(listener: () => void): () => void {
  waiting.add(listener);
  return () => waiting.delete(listener);
}

/**
 * What the user has selected, where that is something to look for: a name in a
 * file, and not half of it.
 */
export function pickedText(selected: string | undefined): string | undefined {
  const text = selected?.trim() ?? "";
  return text === "" || text.length > 200 || /[\r\n]/.test(text)
    ? undefined
    : text;
}

// The rows --------------------------------------------------------------------------

export interface FileRow {
  key: string;
  path: string;
  /** How many lines of it were found. */
  count: number;
  isOpen: boolean;
}

export interface LineRow {
  key: string;
  path: string;
  line: number;
  text: MarkedText;
}

export type FoundRow = FileRow | LineRow;
export const isLine = (row: FoundRow): row is LineRow => "line" in row;

/** No line has a number that begins with a letter. */
export const keyOfFile = (path: string): string => `f ${path}`;

/**
 * The part of a line that is worth the room, with every place in it that has the
 * text. Capitals make no difference, as they don't for the engine.
 */
export function markedIn(
  { text, cut_before, cut_after }: FoundLine,
  wanted: string,
): MarkedText {
  const [low, what] = [text.toLowerCase(), wanted.toLowerCase()];
  // A few letters are written with more of them when they are small.
  const isAlike = low.length === text.length;
  const first = isAlike ? low.indexOf(what) : -1;
  const indent = cut_before ? 0 : text.length - text.trimStart().length;
  let from = indent;
  if (first - indent > BEFORE) {
    from = first - BEFORE;
    const space = text.indexOf(" ", from);
    if (space >= 0 && space < first) from = space + 1;
  }
  // Not in the middle of a character that is written with two.
  if (/[\uDC00-\uDFFF]/.test(text.charAt(from))) from++;
  const start = cut_before || from > indent ? "\u{2026}" : "";
  const end = cut_after ? "\u{2026}" : "";
  const marks: MarkedText["marks"] = [];
  for (let at = first; at >= from; at = low.indexOf(what, at + what.length)) {
    const place = at - from + start.length;
    marks.push({ start: place, end: place + what.length });
  }
  return { text: start + text.slice(from) + end, marks };
}

export function rowsOf(
  { text, found }: NonNullable<Finding["answer"]>,
  closed: ReadonlySet<string>,
): FoundRow[] {
  const files = new Map<string, FoundLine[]>();
  for (const line of found.lines) {
    const lines = files.get(line.path) ?? [];
    lines.push(line);
    files.set(line.path, lines);
  }
  return [...files].flatMap(([path, lines]): FoundRow[] => {
    const isOpen = !closed.has(path);
    const file = { key: keyOfFile(path), path, count: lines.length, isOpen };
    if (!isOpen) return [file];
    const rows = lines.map((it) => ({
      key: `${it.line} ${path}`,
      path,
      line: it.line,
      text: markedIn(it, text),
    }));
    return [file, ...rows];
  });
}
