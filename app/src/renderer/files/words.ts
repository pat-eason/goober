// What the tab of a file says where there is no text to show.

import { FILE_LIMITS } from "@goober/protocol";
import { unhidden } from "../shell/hidden.ts";
import type { Content } from "./data/content.ts";
import type { Row } from "./data/lines.ts";

/** Characters of a line that are read out. */
const SAID = 300;

export interface Saying {
  title: string;
  text?: string;
}

const MB = 1024 * 1024;

export const LOOKING = "Looking at the file…";

/** The tab stays. It can be there again in a moment, and then it is shown. */
export const GONE: Saying = {
  title: "This file isn't there any more",
  text: "It was deleted, moved or renamed. If it comes back, it shows up here.",
};

export const EMPTY: Saying = { title: "This file is empty" };

/** The project doesn't have the folder any more that the file was opened from. */
export const NO_FOLDER: Saying = {
  title: "This file's folder isn't part of the project any more",
};

/** `ok` is for a file that has something in it. */
export const SAYINGS: Readonly<
  Record<Exclude<Content["state"], "ok">, Saying>
> = {
  asks: {
    title: "This file may contain secrets",
    text: "Files with a name like this often have passwords or keys in them. So nothing of it is shown until you want to see it.",
  },
  too_large: {
    title: "This is too large to show here",
    text: `Goober shows files of up to ${FILE_LIMITS.bytes / MB} MB.`,
  },
  large: {
    title: "A lot has changed in this file",
    text: "It can take a moment to show all of it.",
  },
  same: {
    title: "No line is different",
  },
  binary: {
    title: "This isn't text",
    text: "Goober shows only text here, not pictures or programs.",
  },
  marked_binary: {
    title: "This file isn't compared",
    text: "The repository tells git not to compare it line by line.",
  },
  not_utf8: {
    title: "Goober can't read this text",
    text: "It isn't written in UTF-8, as most text is.",
  },
  nested: {
    title: "This is a repository of its own",
    text: "Goober doesn't compare what is in there.",
  },
  not_downloaded: {
    title: "This file is only online so far",
    text: "Goober downloads nothing. Open it in Finder once, and macOS gets it.",
  },
};

/** Under "No line is different", when something about it is. */
export const OTHER_KIND =
  "It is another kind of file than before, such as a link, or a program that can be run.";

/** The button above a change. */
export const VIEWED = {
  next: "Viewed, next file",
  last: "Mark as viewed",
  done: "Viewed",
  back: "Viewed. Click, or press V, to take that back.",
};
export const ALL_VIEWED = "All files are viewed";
export const WHOLE_FILE = "Whole file";
export const ONLY_CHANGES = "Only the changes";

export const SHOW_SECRETS = "Show file";
export const SHOW_ANYWAY = "Show it anyway";

/** For a screen reader, which says it after the name of the text. */
export const COMMENT_HINT =
  "The up and down arrows go from line to line. C writes a comment on the line.";

const KINDS = { line: "", added: ", added", removed: ", removed" } as const;

/** The line that the arrows have come to. */
export const wordsOfRow = (row: Row | undefined): string =>
  row === undefined || row.kind === "part"
    ? ""
    : `Line ${row.number}${KINDS[row.kind]}: ${row.text.trim() === "" ? "empty" : unhidden(row.text.slice(0, SAID), "\t")}`;

export const leftOut = (characters: number): string =>
  `… ${characters.toLocaleString("en")} more ${characters === 1 ? "character" : "characters"}`;

export const onlyFirst = (rows: number, of: number): string =>
  `Only the first ${rows.toLocaleString("en")} of ${of.toLocaleString("en")} lines are shown.`;

/** Below how a file begins. */
export const moreLines = (lines: number): string =>
  `And ${lines.toLocaleString("en")} more ${lines === 1 ? "line" : "lines"}`;
