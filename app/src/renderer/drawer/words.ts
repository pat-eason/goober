// What the drawer says more than once, or about more than one part of it.

import type {
  ChangedFile,
  ChangeKind,
  CompareWith,
  FoundLines,
} from "@goober/protocol";
import { counted } from "../workspaces/words.ts";

export const DRAWER = {
  name: "Files and changes",
  close: "Close files and changes",
  width: "Width of files and changes",
} as const;

/**
 * A project has one folder, and its sessions work in it together. Nothing is
 * said of that while there is only one session.
 */
export const sharedBy = (sessions: number): string | undefined =>
  sessions > 1 ? counted(sessions, "session", "sessions") : undefined;

export const aboutShared = (project: string): string =>
  `Every session of ${project} works in this folder and sees the same files and changes.`;

/** For a folder of the user's own. The page of the project says what that means. */
export const FOLDER_ONLY = "Not isolated";

/** After "Compared with". */
export const COMPARED_WITH: Readonly<Record<CompareWith, string>> = {
  since_base: "the branch's start",
  uncommitted: "the last commit",
};

/** Before what a file is called in the commit. */
export const RENAMED_FROM = "Renamed from";

/** Going by the name. Nobody has looked inside. */
export const SECRETS = "May contain secrets";

/** Finding a text in all files. */
export const FIND = {
  name: "Find in files",
  clear: "Clear",
  list: "Lines that were found",
  looking: "Looking through the files\u{2026}",
  old: "Files have changed since.",
  again: "Search again",
  nothing: (text: string) => `Nothing found for \u{201c}${text}\u{201d}`,
  why: "Goober leaves out what git ignores, files that may contain secrets, and files that are very large or aren't text.",
  line: (at: number) => `Line ${at}`,
  lines: (count: number) => counted(count, "line", "lines"),
} as const;

/** How much there is, and whether that is all of it. */
export function foundIn({ lines, files, end }: FoundLines): string {
  const inFiles = counted(
    new Set(lines.map(({ path }) => path)).size,
    "file",
    "files",
  );
  if (end === "more_lines")
    return `The first ${FIND.lines(lines.length)}, in ${inFiles}. More text finds fewer.`;
  // The list says it when there is none.
  const all =
    lines.length === 0 ? "" : `${FIND.lines(lines.length)} in ${inFiles}`;
  if (end === "all") return all;
  const some = `Only ${counted(files, "file was", "files were")} looked through, because there are so many.`;
  return all === "" ? some : `${all}. ${some}`;
}

/** Those are left out by their names, so nobody has looked inside. */
export const notSearched = (count: number): string | undefined =>
  count === 0
    ? undefined
    : count === 1
      ? "1 file or folder wasn't searched. It may contain secrets, or is a repository of its own."
      : `${count.toLocaleString("en")} files or folders weren't searched. They may contain secrets, or are repositories of their own.`;

/** Nothing for the usual one. The numbers of lines say it. */
const KINDS: Readonly<Record<ChangeKind, string | undefined>> = {
  added: "Added",
  modified: undefined,
  deleted: "Deleted",
  renamed: "Renamed",
  type_changed: "Another kind of file",
  conflicted: "In conflict",
  nested: "A repository of its own",
  staged_only: "Added, then deleted",
  hidden: "Hidden from git",
};

/** What there is to know about a changed file besides its lines. */
export function wordsFor(file: ChangedFile): string[] {
  const { kind, untracked, hidden, staged_differs, secrets_hint } = file;
  const words = [
    untracked ? "New" : KINDS[kind],
    hidden !== null && kind !== "hidden" ? KINDS.hidden : undefined,
    staged_differs && kind !== "staged_only" ? "Staged differently" : undefined,
    secrets_hint ? SECRETS : undefined,
  ];
  return words.filter((word) => word !== undefined);
}
