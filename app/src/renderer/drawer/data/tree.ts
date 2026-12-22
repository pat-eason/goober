// The tree of a folder as rows, one below the other. Only folders that are open
// have been read, each by itself.

import type { FileEntry, FileList } from "@goober/protocol";
import { explain } from "../../nav/data/problems.ts";
import { counted } from "../../workspaces/words.ts";
import type { Seen } from "./look.ts";

interface Row {
  /** No path has two slashes, so nothing else has the key of a note. */
  key: string;
  /** How many folders it is in. */
  depth: number;
  /** The path of the folder that it is in. The top has an empty one. */
  inside: string;
}

export interface EntryRow extends Row {
  entry: FileEntry;
  path: string;
  /** Undefined for what can't be opened here. */
  isOpen: boolean | undefined;
  /** Among everything in the same folder, from 1. */
  at: number;
  of: number;
}

/** What there is to say about a folder that is open, in place of its files. */
export interface NoteRow extends Row {
  note: string;
}

export type TreeRow = EntryRow | NoteRow;
export const isEntry = (row: TreeRow): row is EntryRow => "entry" in row;

export const pathIn = (folder: string, name: string): string =>
  folder === "" ? name : `${folder}/${name}`;

/** Every folder that has to be read, which is each whose parents are open too. */
export function foldersShown(open: ReadonlySet<string>): string[] {
  const isShown = (path: string): boolean => {
    const end = path.lastIndexOf("/");
    return (
      end < 0 || (open.has(path.slice(0, end)) && isShown(path.slice(0, end)))
    );
  };
  return ["", ...[...open].filter(isShown).sort()];
}

const { compare } = new Intl.Collator("en", {
  numeric: true,
  sensitivity: "base",
});
const sorted = new WeakMap<FileList, FileEntry[]>();

/** Folders come first, and names are sorted as in Finder. */
function sortedIn(list: FileList): FileEntry[] {
  const known = sorted.get(list);
  if (known) return known;
  const rank = ({ kind }: FileEntry) => (kind === "folder" ? 0 : 1);
  const all = [...list.entries].sort(
    (a, b) => rank(a) - rank(b) || compare(a.name, b.name),
  );
  sorted.set(list, all);
  return all;
}

/** What a list leaves out. The choice above the tree says it of ignored files. */
export function leftOut(list: FileList): string[] {
  const { entries, truncated, unnamed, ignored } = list;
  const notes: string[] = [];
  if (truncated)
    notes.push(
      `Only the first ${entries.length.toLocaleString("en")} of these are listed`,
    );
  if (unnamed > 0)
    notes.push(
      `${counted(unnamed, "more has a name", "more have names")} that ${unnamed === 1 ? "isn't" : "aren't"} text`,
    );
  if (entries.length === 0 && unnamed === 0)
    notes.push(ignored > 0 ? "Only files that git ignores" : "Empty");
  return notes;
}

/**
 * `seen` has what is known of each folder in `foldersShown`. Of the top only its
 * entries are here, because the drawer has more room to say the rest.
 */
export function rowsOf(
  seen: ReadonlyMap<string, Seen<FileList>>,
  open: ReadonlySet<string>,
): TreeRow[] {
  const rows: TreeRow[] = [];
  const add = (folder: string, depth: number) => {
    const found = seen.get(folder);
    if (!found) return;
    const { answer, problem, isSlow } = found;
    const all = answer ? sortedIn(answer) : [];
    for (const [at, entry] of all.entries()) {
      const path = pathIn(folder, entry.name);
      const isOpen = entry.kind === "folder" ? open.has(path) : undefined;
      rows.push({
        key: path,
        depth,
        inside: folder,
        entry,
        path,
        isOpen,
        at: at + 1,
        of: all.length,
      });
      if (isOpen) add(path, depth + 1);
    }
    if (folder === "") return;
    const notes = answer ? leftOut(answer) : [];
    if (problem !== undefined)
      notes.push(
        answer
          ? `${explain(problem)} This is how it was before.`
          : explain(problem),
      );
    else if (!answer && isSlow) notes.push("Looking…");
    for (const note of notes)
      rows.push({ key: `${folder}//${note}`, depth, inside: folder, note });
  };
  add("", 0);
  return rows;
}

/**
 * The next row with a name that begins with what was typed. A letter that is
 * typed again and again goes from one to the next.
 */
export function rowBy(
  typed: string,
  rows: readonly TreeRow[],
  from: number,
): TreeRow | undefined {
  const isSame = [...typed].every((letter) => letter === typed[0]);
  const text = (isSame ? (typed[0] ?? "") : typed).toLowerCase();
  const first = from + (isSame ? 1 : 0);
  for (let step = 0; step < rows.length; step++) {
    const row = rows[(first + step) % rows.length];
    if (row && isEntry(row) && row.entry.name.toLowerCase().startsWith(text))
      return row;
  }
  return undefined;
}
