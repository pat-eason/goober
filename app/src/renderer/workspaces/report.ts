// What is in a workspace that a new copy of its branch would not have, in words.

import type {
  ReportGroup,
  ReportKind,
  WorkspaceReport,
} from "@goober/protocol";
import { counted } from "./words.ts";

interface Words {
  title: string;
  /** What is counted, one and many. */
  unit: readonly [string, string];
  /** What becomes of it. */
  note?: string;
}

/** In the order they are shown: first what is lost most easily. */
export const KINDS: Readonly<Record<ReportKind, Words>> = {
  changed: {
    title: "Changed and not committed",
    unit: ["file", "files"],
  },
  untracked: {
    title: "New files that git doesn't know",
    unit: ["item", "items"],
  },
  ignored: {
    title: "Ignored by git",
    unit: ["item", "items"],
    note: "Git says nothing about these, so nobody else would either.",
  },
  hidden: {
    title: "Files that git was told not to look at",
    unit: ["file", "files"],
    note: "If one of them was changed, git doesn't say so.",
  },
  detached_commit: {
    title: "Commits that are on no branch",
    unit: ["commit", "commits"],
    note: "Goober makes a branch for them first, so they stay in the repository.",
  },
  operation: {
    title: "Git is in the middle of something",
    unit: ["operation", "operations"],
    note: "It can only go on after the folder was put back.",
  },
  parked_run: {
    title: "Parked coding sessions",
    unit: ["session", "sessions"],
    note: "They can only go on after the folder was put back.",
  },
  nested_repository: {
    title: "Other repositories inside this folder",
    unit: ["repository", "repositories"],
    note: "They go to the Trash with it.",
  },
  nested_worktree: {
    title: "Other git worktrees inside this folder",
    unit: ["worktree", "worktrees"],
    note: "As long as one is there, this folder can't be moved.",
  },
  submodule: {
    title: "Submodules",
    unit: ["submodule", "submodules"],
    note: "They go to the Trash with what is in them.",
  },
  branch_commit: {
    title: "Commits that are only on this branch",
    unit: ["commit", "commits"],
    note: "They stay in your repository, with the branch.",
  },
};

const ORDER = Object.keys(KINDS) as ReportKind[];

/** A newer engine can have a kind that nobody knows here. */
export const wordsOf = (kind: ReportKind): Words =>
  KINDS[kind] ?? { title: `Something else: ${kind}`, unit: ["item", "items"] };

export const inOrder = (groups: readonly ReportGroup[]): ReportGroup[] =>
  [...groups].sort((a, b) => place(a.kind) - place(b.kind));

const place = (kind: ReportKind): number => {
  const at = ORDER.indexOf(kind);
  return at < 0 ? ORDER.length : at;
};

/**
 * How much there is. What could not be checked is never said to be nothing, and
 * what is known of it is only the least there can be.
 */
export function amount({ kind, checked, count }: ReportGroup): string {
  const known = counted(count, ...wordsOf(kind).unit);
  if (checked) return known;
  return count === 0
    ? "Could not check"
    : `Could not check all of it, at least ${known}`;
}

/**
 * Whether a file can be among the changed ones only because no filter ran. Git
 * LFS puts its filter into the settings of the user, so many have one for every
 * repository. Without a changed file there is nothing to explain.
 */
export const listsFiltered = ({
  filters_off,
  groups,
}: WorkspaceReport): boolean =>
  filters_off &&
  groups.some(({ kind, count }) => kind === "changed" && count > 0);

export interface Line {
  /** The top folder, when there is more than one thing in it. */
  folder?: string;
  items: { text: string; copied: boolean }[];
}

/** What git ignores, with one line for each folder at the top. */
export function ignoredLines(items: ReportGroup["items"]): Line[] {
  const folderOf = (text: string) => /^[^/]+\/(?=.)/.exec(text)?.[0];
  const lines = Map.groupBy(items, ({ text }) => folderOf(text) ?? text);
  return [...lines].map(([folder, items]) =>
    items.length === 1
      ? { items }
      : {
          folder,
          items: items.map(({ text, copied }) => ({
            text: text.startsWith(folder) ? text.slice(folder.length) : text,
            copied,
          })),
        },
  );
}

export interface Change {
  kind: ReportKind;
  added: string[];
  gone: string[];
  /** For what is not in the lists, and when one could be checked only once. */
  was: string;
  now: string;
}

/**
 * What is different between the report that the user agreed to and the one after
 * it. Nothing when only what is inside of something in it has changed.
 */
export function changes(old: WorkspaceReport, now: WorkspaceReport): Change[] {
  const empty = (kind: ReportKind): ReportGroup => ({
    kind,
    checked: true,
    count: 0,
    items: [],
  });
  const groupIn = ({ groups }: WorkspaceReport, kind: ReportKind) =>
    groups.find((group) => group.kind === kind) ?? empty(kind);
  const kinds = new Set([...old.groups, ...now.groups].map(({ kind }) => kind));
  const texts = ({ items }: ReportGroup) =>
    new Set(items.map(({ text }) => text));
  return [...kinds].flatMap((kind) => {
    const [before, after] = [groupIn(old, kind), groupIn(now, kind)];
    const [had, has] = [texts(before), texts(after)];
    const change: Change = {
      kind,
      added: [...has].filter((text) => !had.has(text)),
      gone: [...had].filter((text) => !has.has(text)),
      was: amount(before),
      now: amount(after),
    };
    const same =
      change.added.length === 0 &&
      change.gone.length === 0 &&
      change.was === change.now;
    return same ? [] : [change];
  });
}
