// What may be pasted into a program, and what the user has to see first.
//
// Text from the clipboard can be something else than what was copied: a page
// can put a line break into it, which runs a command at once, or a sequence
// that ends the paste early, so that the rest counts as typed.

import { parts, unhidden } from "../../shell/hidden.ts";

/** What a person types has none of these, so a program never gets them. */
const CONTROLS = /[\p{Cc}--[\t\n\r]]/gv;

const LINE_END = /\r\n?|\n/g;

/** Enough to recognise what it is. Laying out a megabyte takes seconds. */
const PREVIEW_LINES = 40;
const PREVIEW_CHARACTERS = 4_000;

export interface Paste {
  /** What the program gets. A line ends as if Return was pressed. */
  text: string;
  lines: number;
  /** Control characters that were taken out. */
  removed: number;
  /** Characters that nobody would see. They stay. */
  hidden: number;
  /** The user has to look at it first. */
  ask: boolean;
}

export function inspectPaste(copied: string): Paste {
  let removed = 0;
  const clean = copied.replace(CONTROLS, () => {
    removed += 1;
    return "";
  });
  let ends = 0;
  const text = clean.replace(LINE_END, () => {
    ends += 1;
    return "\r";
  });
  const unseen = parts(text, "\r\t").filter((it) => typeof it !== "string");
  const hidden = unseen.length;
  return {
    text,
    // Nothing after the last line end is no line of its own.
    lines: text.endsWith("\r") ? ends : ends + 1,
    removed,
    hidden,
    ask: ends > 0 || removed > 0 || hidden > 0,
  };
}

/** The beginning of it, with what is hidden made visible. */
export function previewOf({ text }: Paste): { shown: string; more: boolean } {
  const start = text.slice(0, PREVIEW_CHARACTERS);
  const shown = start.split("\r").slice(0, PREVIEW_LINES).join("\n");
  return { shown: unhidden(shown), more: shown.length < text.length };
}

/**
 * As the program gets it. One that has asked for it is told where a paste
 * begins and ends, and can then show the lines without running them.
 */
export const bracketed = (text: string, wanted: boolean): string =>
  wanted ? `\x1b[200~${text}\x1b[201~` : text;
