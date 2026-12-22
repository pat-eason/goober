// What the drawer shows, where that isn't just what is stored of it.

import type { CompareWith, Drawer, ProjectFolder } from "@goober/protocol";
import { useSyncExternalStore } from "react";

/**
 * On its first opening it shows what has changed, because somebody's agents have
 * just worked there. The engine has something else for a drawer that nobody has
 * used, and that is how one is known.
 */
export const FIRST_VIEW = {
  part: "changes",
  compare: "since_base",
} as const satisfies Partial<Drawer>;

export const isUnused = ({ part, compare, selection, folder }: Drawer) =>
  part === "files" &&
  compare === "uncommitted" &&
  selection === null &&
  folder === null;

/** A folder of the user's own has no branch that Goober began in it. */
export const hasStart = ({ repository_id }: ProjectFolder): boolean =>
  repository_id !== null;

export const compareIn = (
  folder: ProjectFolder,
  { compare }: Pick<Drawer, "compare">,
): CompareWith => (hasStart(folder) ? compare : "uncommitted");

// The tree of a folder -------------------------------------------------------------

/**
 * How the user has left the tree. It is the same in every session of a project,
 * and only in memory, because it has names of files in it.
 */
export interface TreeView {
  /** The folders that are open, by their paths. */
  open: ReadonlySet<string>;
  /** Also what git ignores. */
  ignored: boolean;
  /** The path of the row that the keys are about. */
  current: string | undefined;
}

const CLOSED: TreeView = {
  open: new Set(),
  ignored: false,
  current: undefined,
};
const views = new Map<string, TreeView>();
const listeners = new Set<() => void>();
const watch = (changed: () => void) => {
  listeners.add(changed);
  return () => listeners.delete(changed);
};

export const treeView = (id: string): TreeView => views.get(id) ?? CLOSED;

export function changeTree(id: string, change: Partial<TreeView>): void {
  views.set(id, { ...treeView(id), ...change });
  for (const listener of [...listeners]) listener();
}

/** Open every folder that this file is in, and go to it. */
export function showInTree(id: string, path: string): void {
  const open = new Set(treeView(id).open);
  for (let end = path.indexOf("/"); end >= 0; end = path.indexOf("/", end + 1))
    open.add(path.slice(0, end));
  changeTree(id, { open, current: path });
}

export function useTreeView(id: string): TreeView {
  const read = () => treeView(id);
  return useSyncExternalStore(watch, read, read);
}
