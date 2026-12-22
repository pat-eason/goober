// What the drawer says more than once, or about more than one part of it.

import type { ChangedFile, ChangeKind, CompareWith } from "@goober/protocol";
import { counted } from "../workspaces/words.ts";

export const DRAWER = {
  name: "Files and changes",
  close: "Close files and changes",
  width: "Width of files and changes",
  size: "Drag to change the width. Double-click to put it back.",
} as const;

/**
 * A project has one folder, and its sessions work in it together. Nothing is
 * said of that while there is only one session.
 */
export const sharedBy = (sessions: number): string | undefined =>
  sessions > 1
    ? `Shared by ${counted(sessions, "session", "sessions")}`
    : undefined;

export const aboutShared = (project: string): string =>
  `Every session of ${project} works in this folder and sees the same files and changes.`;

/** For a folder of the user's own. The page of the project says what that means. */
export const FOLDER_ONLY = "Folder, not isolated";

/** After "Compared with". */
export const COMPARED_WITH: Readonly<Record<CompareWith, string>> = {
  since_base: "the branch's start",
  uncommitted: "the last commit",
};

/** Before what a file is called in the commit. */
export const RENAMED_FROM = "Renamed from";

/** Going by the name. Nobody has looked inside. */
export const SECRETS = "May contain secrets";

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
