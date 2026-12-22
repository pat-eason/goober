// What the drawer says more than once, or about more than one part of it.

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
