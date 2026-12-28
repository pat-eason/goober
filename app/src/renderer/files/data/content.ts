// What is in a file, and what has changed in it. It is asked for while the tab of
// the file is on display, and each answer takes the place of the whole one before
// it, so what is shown is always one state of the file.

import type {
  CompareWith,
  DiffState,
  FileState,
  LineCount,
} from "@goober/protocol";
import { call } from "../../shell/engine.ts";
import { type Row, rowsOfHunks, rowsOfText, widthOf } from "./lines.ts";

export interface Content {
  /** `asks` until the user wants to see a file that may contain secrets. */
  state: FileState | DiffState | "asks";
  rows: readonly Row[];
  /** Characters in the longest of them. */
  width: number;
  /** All lines of the file, when `rows` doesn't have all of them. */
  of: number | undefined;
  /** How many lines were added and removed, as far as somebody counted. */
  lines: LineCount | null;
  /** It is another kind of file now, such as a link or a program. */
  isOtherKind: boolean;
  /** Of a change: these are all lines of the file, not only those around it. */
  isAll: boolean;
  /** Of a change: the file is on both sides, so lines can be left out of `rows`. */
  hasMore: boolean;
  /** It may contain secrets, so what its lines say is kept nowhere. */
  isSecret: boolean;
}

const content = (
  state: Content["state"],
  more: Partial<Content> = {},
): Content => ({
  state,
  rows: [],
  width: 0,
  of: undefined,
  lines: null,
  isOtherKind: false,
  isAll: false,
  hasMore: false,
  isSecret: false,
  ...more,
});

/**
 * The files that may contain secrets and that the user wants to see, by their
 * ids. Only here, so it is asked again once Goober was closed.
 */
const agreed = new Set<string>();
export const agreeTo = (ref: string): void => {
  agreed.add(ref);
};

export interface Asked {
  ref: string;
  /** The folder that it is in, and where in there it is. */
  folder: string;
  path: string;
}

/** Asks for all of a file. */
export function whole({ ref, folder, path }: Asked): () => Promise<Content> {
  let last: { text: string; content: Content } | undefined;
  return async () => {
    const { state, text, secrets_hint } = await call("files.read", {
      workspace_id: folder,
      path,
    });
    if (text === null) return content(state);
    // Nothing of it goes any further than this.
    if (secrets_hint && !agreed.has(ref)) return content("asks");
    const of = text.truncated ? text.lines : undefined;
    // Something else in the folder has changed, as mostly.
    if (last?.text === text.text && last.content.of === of) return last.content;
    const rows = rowsOfText(text.text);
    last = {
      text: text.text,
      content: content(state, {
        rows,
        width: widthOf(rows),
        of,
        isSecret: secrets_hint,
      }),
    };
    return last.content;
  };
}

/** Asks for what has changed in it. */
export function changed(
  { ref, folder, path }: Asked,
  compare: CompareWith,
  how: {
    /** What the file is called in the commit, if that is another name. */
    before: () => string | null;
    /** Although there is a lot. */
    anyway: boolean;
    /** Every line of the file. */
    all: boolean;
  },
): () => Promise<Content> {
  return async () => {
    const old_path = how.before();
    const { state, hunks, lines, old, secrets_hint, ...diff } = await call(
      "files.diff",
      {
        workspace_id: folder,
        path,
        compare,
        ...(old_path !== null && { old_path }),
        ...((how.anyway || how.all) && { show_anyway: true }),
        ...(how.all && { all_lines: true }),
      },
    );
    const isOtherKind =
      old !== null && diff.new !== null && old.kind !== diff.new.kind;
    const about = {
      lines,
      isOtherKind,
      isAll: how.all,
      hasMore: old !== null && diff.new !== null,
      isSecret: secrets_hint,
    };
    if (state !== "ok") return content(state, about);
    // Nothing of it goes any further than this.
    if (secrets_hint && !agreed.has(ref)) return content("asks");
    const rows = rowsOfHunks(hunks);
    return content(state, { ...about, rows, width: widthOf(rows) });
  };
}
