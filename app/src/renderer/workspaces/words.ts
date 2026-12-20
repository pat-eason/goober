// What is said in the same words wherever it is said.

/**
 * Where a worktree is made, and where it is described. People take a separate
 * folder for a wall, and it is none.
 */
export const NOT_A_SANDBOX =
  "Separate files and branch, not a sandbox. Programs running here can still reach your other files, and share this repository's git settings, hooks and stashes.";

/** The same for a folder of the user's own. */
export const NOT_ISOLATED =
  "Folder, not isolated. Agents and terminals change these files directly. Goober never moves or deletes this folder.";

/** At the one field whose text Goober runs in a shell. */
export const ABOUT_SETUP =
  "Runs once in the new workspace through your shell. Only what you type here. Do not put secrets in it. A command such as an install runs the repository's own scripts.";

/** Before a folder goes to the Trash, and before it comes back. */
export const NOT_STAGED =
  "When the folder goes to the Trash and comes back, git has forgotten which changes were staged. The changes themselves stay.";

export const counted = (count: number, one: string, many: string): string =>
  `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/** The short name of a branch, remote branch or tag, as people say it. */
export const shortRef = (name: string): string =>
  name.replace(/^refs\/(heads|remotes|tags)\//, "");
