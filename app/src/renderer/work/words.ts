// The words for what has changed in the folder of a project.

import type { Project, WorkChanges, WorkspaceState } from "@goober/protocol";
import { ago } from "../home/when.ts";

export const WORK = "Your work";
export const NOT_YET = "Not checked yet";
export const NONE = "No changes";
const NO_GIT = "Not in git";
const NO_ANSWER = "Changes unknown";

/** Where there is no more room than for a word or two. Nothing for `ready`. */
export const FOLDERS: Partial<Record<WorkspaceState, string>> = {
  creating: "Making its folder",
  setup_running: "Setting up",
  setup_failed: "Setup failed",
  missing: "Folder missing",
  removing: "Moving to the Trash",
  trashed: "Moved to the Trash",
  forgotten: "No folder",
};

/** The same for one that git could never make, or never finished. */
const UNMADE: typeof FOLDERS = {
  missing: "Folder not made",
  setup_failed: "Folder not finished",
};

/** Older than this it says when it was. The engine looks every half minute. */
const OLD_MS = 2 * 60_000;

export const files = (count: number, isAll = true): string => {
  const number = count.toLocaleString("en");
  if (!isAll) return `${number} files or more`;
  return count === 1 ? "1 file" : `${number} files`;
};

/** On a button that leads to them. */
export const changedFiles = (count: number, isAll: boolean): string => {
  const number = count.toLocaleString("en");
  if (!isAll) return `${number} or more changed files`;
  return count === 1 ? "1 changed file" : `${number} changed files`;
};

/** "Checked 5 min ago", once that says something. */
export function agedWords(then: number, now: number): string | undefined {
  if (now - then < OLD_MS) return undefined;
  const since = ago(then, now);
  return /^\d/.test(since) ? `${since} ago` : since;
}

export interface ChangeWords {
  /** Instead of numbers. */
  word: string | undefined;
  /** All of it, as sentences. */
  said: string;
  /** What the numbers leave out. */
  about?: string;
}

export function changeWords(
  changes: WorkChanges,
  { workspace }: Pick<Project, "workspace">,
  unmade = false,
): ChangeWords {
  const folder = (unmade ? UNMADE : FOLDERS)[workspace.state];
  if (folder !== undefined) return { word: folder, said: folder };
  if (changes.state === "not_read") return { word: NOT_YET, said: NOT_YET };
  if (changes.state === "unknown")
    return changes.code === "diff_unavailable"
      ? { word: NO_GIT, said: "This folder is in no git repository." }
      : { word: NO_ANSWER, said: "Goober couldn't read what has changed." };
  const { files: count, added, removed, uncommitted, is_all } = changes;
  const since =
    workspace.kind === "worktree"
      ? "since the work began"
      : "since the last commit";
  if (count === 0) return { word: NONE, said: `Nothing has changed ${since}.` };
  const line = added === 1 ? "line" : "lines";
  const lines = `${added.toLocaleString("en")} ${line} added, ${removed.toLocaleString("en")} removed.`;
  const open =
    uncommitted === 0
      ? "All of it is committed."
      : `${files(uncommitted)} not committed.`;
  const about = workspace.kind === "worktree" ? open : "Not committed.";
  return {
    word: undefined,
    said: `${files(count, is_all)} changed ${since}. ${lines}${about === open ? ` ${open}` : ""}`,
    about,
  };
}

/** Below the list, for the lines that say nothing about a pull request. */
export const withoutGitHub = (projects: number): string =>
  `Pull requests are off for ${projects === 1 ? "one of these" : `${projects.toLocaleString("en")} of these`}. To turn them on, open a project and choose Pull request beside its tabs.`;
