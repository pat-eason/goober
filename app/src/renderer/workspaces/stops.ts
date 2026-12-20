// How far the making of a workspace is, from what the engine says. Where it
// doesn't say which of two things it is doing, neither does this.

import type { WorkspaceState } from "@goober/protocol";

export type Stop = "done" | "now" | "halted" | "later" | "left out";

interface Progress {
  folder: Stop;
  files: Stop;
  command: Stop;
}

/** They can only come from the command, so everything before it was done. */
const FROM_COMMAND = [
  "setup_command_failed",
  "setup_timed_out",
  "setup_cancelled",
  "setup_not_started",
];

/** Git didn't finish the folder, or it isn't there. */
const FROM_FOLDER = [
  "workspace_incomplete",
  "workspace_missing",
  "worktree_not_made",
  "checkout_filter_failed",
];

/**
 * - `files`: whether there are any to copy.
 * - `runs`: whether there is a command, and it wasn't left out.
 * - `printed`: whether the command has said something, so it has run.
 *
 * Nothing when the reason of a failure doesn't tell how far it was.
 */
export function progressOf(
  state: WorkspaceState,
  {
    files,
    runs,
    printed,
    failure,
  }: {
    files: boolean;
    runs: boolean;
    printed: boolean;
    failure: string | undefined;
  },
): Progress | undefined {
  const done = { folder: "done", files: "done" } as const;
  const command = (stop: Stop) => (runs ? stop : "left out");
  if (state === "creating")
    return { folder: "now", files: "later", command: command("later") };
  if (state === "setup_running") {
    if (!files || printed) return { ...done, command: "now" };
    // With a command the engine is at one of the two, and doesn't say at which.
    return { ...done, files: "now", command: command("now") };
  }
  if (state === "setup_failed") {
    if (failure === undefined) return undefined;
    if (printed || FROM_COMMAND.includes(failure))
      return { ...done, command: "halted" };
    if (failure.startsWith("copy_"))
      return { ...done, files: "halted", command: command("later") };
    if (FROM_FOLDER.includes(failure))
      return { folder: "halted", files: "later", command: command("later") };
    return undefined;
  }
  return { ...done, command: command("done") };
}
