// What has changed in a folder, and which of it the user has viewed.

import type {
  ChangedFile,
  ChangeList,
  CompareWith,
  ViewedMark,
} from "@goober/protocol";
import { Refusal } from "../../nav/data/problems.ts";
import { call } from "../../shell/engine.ts";
import type { Look } from "./look.ts";

export interface ChangesSeen {
  list: ChangeList;
  /** By path. Undefined when nobody could say which files were viewed. */
  marks: ReadonlyMap<string, ViewedMark | null> | undefined;
}

type Marks = NonNullable<ChangesSeen["marks"]>;

async function marksOf(
  workspace_id: string,
  paths: string[],
): Promise<Marks | undefined> {
  if (paths.length === 0) return new Map();
  try {
    const { marks } = await call("files.viewed_list", { workspace_id, paths });
    return new Map(paths.map((path, at) => [path, marks[at] ?? null]));
  } catch {
    // The list says what has changed also without them.
    return undefined;
  }
}

/** What isn't committed yet, for whoever needs it once. */
export const changedNow = async (
  workspace_id: string,
): Promise<readonly ChangedFile[]> => {
  const compare = "uncommitted";
  return (await call("workspace.changes", { workspace_id, compare })).files;
};

/** Both together, so that no file looks viewed with contents nobody has seen. */
export async function lookAtChanges(
  workspace_id: string,
  compare: CompareWith,
): Promise<ChangesSeen> {
  const list = await call("workspace.changes", { workspace_id, compare });
  return lookAtMarks(workspace_id, { list });
}

/** The same files, and which of them are viewed now. Git isn't asked for it. */
export async function lookAtMarks(
  workspace_id: string,
  { list }: Pick<ChangesSeen, "list">,
): Promise<ChangesSeen> {
  const paths = list.files.map(({ path }) => path);
  return { list, marks: await marksOf(workspace_id, paths) };
}

/** Whether git or the look at the files took too long for all of it. */
export const isOpen = ({ list, marks }: ChangesSeen): boolean =>
  list.untracked_unknown ||
  marks === undefined ||
  [...marks.values()].includes("unknown");

/**
 * Say that the user has viewed this file as it is now, or take that back. The
 * mark is for contents, and the engine says for which.
 */
export async function setViewed(
  workspace_id: string,
  compare: CompareWith,
  look: Look<ChangesSeen>,
  { path, old_path }: ChangedFile,
  viewed: boolean,
): Promise<void> {
  if (viewed) {
    const { content_id } = await call("files.diff", {
      workspace_id,
      path,
      compare,
      ...(old_path === null ? {} : { old_path }),
    });
    if (content_id === null)
      throw new Refusal(
        "This file is too large to be marked as viewed, or keeps changing.",
      );
    await call("files.mark_viewed", { workspace_id, path, content_id });
  } else await call("files.unmark_viewed", { workspace_id, path });
  const now = await marksOf(workspace_id, [path]);
  look.change((seen) => ({
    ...seen,
    marks: seen.marks && now && new Map([...seen.marks, ...now]),
  }));
}

export interface Summary {
  files: ChangedFile[];
  /** Somebody told git not to look at these. Nobody knows if they changed. */
  hidden: ChangedFile[];
  /** How many have changed, also those that aren't listed. */
  count: number;
  /** There can be more than `count`. */
  isAtLeast: boolean;
  added: number;
  removed: number;
  /** Files whose lines nobody counted, although they have lines. */
  uncounted: number;
}

export function summaryOf(list: ChangeList): Summary {
  const files = list.files.filter(({ hidden }) => hidden === null);
  const hidden = list.files.filter(({ hidden }) => hidden !== null);
  const count = Math.max(list.count - hidden.length, files.length);
  const sum = { added: 0, removed: 0, uncounted: 0 };
  for (const { lines, binary } of files) {
    sum.added += lines?.added ?? 0;
    sum.removed += lines?.removed ?? 0;
    if (lines === null && !binary) sum.uncounted++;
  }
  // Files that aren't listed can be in the count. All else that is missing isn't.
  const isCounted = count > files.length && !list.untracked_unknown;
  const isAtLeast = !list.complete && !isCounted;
  return { files, hidden, count, isAtLeast, ...sum };
}

/**
 * A mark is for contents. These have none of their own: a file that was never in
 * the commit and is gone again, and a repository in this one. Nobody knows of a
 * hidden one whether there is anything to view.
 */
export const canBeViewed = ({ kind, hidden }: ChangedFile): boolean =>
  hidden === null && kind !== "staged_only" && kind !== "nested";

/** The next one after `path` that wasn't viewed as it is now, from the top again. */
export function nextToView(
  files: readonly ChangedFile[],
  marks: Marks,
  path: string,
): string | undefined {
  const at = files.findIndex((file) => file.path === path) + 1;
  return [...files.slice(at), ...files.slice(0, at)].find(
    (file) =>
      file.path !== path &&
      canBeViewed(file) &&
      marks.get(file.path) !== "viewed",
  )?.path;
}

export interface Viewed {
  viewed: number;
  /** How many there are to view. */
  of: number;
}

export function viewedIn(
  { files, count }: Pick<Summary, "files" | "count">,
  marks: Marks,
): Viewed {
  const own = files.filter(canBeViewed);
  return {
    viewed: own.filter(({ path }) => marks.get(path) === "viewed").length,
    of: count - (files.length - own.length),
  };
}
