// What is said in the same words wherever it is said.

import { agoWords } from "../home/when.ts";
import { unhidden } from "../shell/hidden.ts";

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

// The states of a workspace and what the user can do about each. Whatever tells
// about one takes its words from here, so that a button is called the same on
// every page and in every sentence that names it.

/** A setup that ended without being done. */
export const SETUP = {
  failed: "Setup didn't finish",
  stopped: "Setup stopped",
  fine: "The workspace and its branch are fine. Terminals and coding agents wait until setup works, or until you choose to go without it.",
  again: "Run setup again",
  change: "Change the steps",
  skip: "Use it as it is",
} as const;

export const FOLDER = {
  facts: "Folder and branch",
  gone: "This workspace's folder is gone",
  trashed: "The workspace is in the Trash",
  /** What has its branch in a repository, and what is only a folder. */
  safe: {
    worktree:
      "It was moved or deleted outside Goober. Your sessions and everything you committed are safe.",
    folder: "It was moved or deleted outside Goober. Your sessions are safe.",
  },
  rebuild: "Rebuild",
  check: "Check again",
  restore: "Put it back",
  forget: "Forget it",
} as const;

/** A folder that git could not make, or did not finish. */
export const UNMADE = {
  title: "Goober couldn't make this workspace",
  half: "Git didn't finish this workspace",
  safe: "Your own checkout is as it was.",
  said: "What git said",
  unknown: "Goober can't tell why.",
  again: "Try again",
  trash: `There is something in its folder, so Goober leaves it alone. Move it to the Trash, and then choose ${FOLDER.rebuild}.`,
} as const;

/** When Goober can't get it out of the Trash itself. */
export const DRAG_IT_BACK = `Drag it back to where it was, and choose ${FOLDER.rebuild}. Goober then takes it as it is.`;

/** The ways out when the folder is gone: what each is for, and what it does. */
export const WAYS_OUT = {
  rebuild: {
    title: "Rebuild it from its branch",
    text: "Makes the folder again with everything you committed. Uncommitted edits and ignored files, such as .env, can't come back this way.",
  },
  check: {
    title: "I've put it back",
    text: "Checks the old place and reconnects the folder just as it is, with your edits and ignored files.",
  },
  forget: {
    title: "Forget this folder",
    text: {
      worktree:
        "Closes the project for good. Its sessions stay to read, and the branch stays in your repository.",
      folder: "Closes the project for good. Its sessions stay to read.",
    },
  },
} as const;

/** Talking to agents needs no folder. */
export const CAN_TALK = "Sessions still work.";

/** Before a folder goes to the Trash, and before it comes back. */
export const NOT_STAGED =
  "When the folder goes to the Trash and comes back, git has forgotten which changes were staged. The changes themselves stay.";

export const counted = (count: number, one: string, many: string): string =>
  `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/** The short name of a branch, remote branch or tag, as people say it. */
export const shortRef = (name: string): string =>
  name.replace(/^refs\/(heads|remotes|tags)\//, "");

/** Beside the button that fetches. */
export const fetchedWords = (at: number | null, now: number): string =>
  at === null
    ? "Fetch to see what others have pushed."
    : `Last fetched ${agoWords(at, now)}.`;

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

/**
 * On its button. All of the hosts, because an agent can have changed where it goes,
 * and whoever clicks agrees to that. None is known when no remote can be reached.
 */
export const fetchFromWords = (hosts: readonly string[]): string =>
  hosts.length === 0
    ? "Fetch"
    : `Fetch from ${LIST.format(hosts.map((host) => unhidden(host, "")))}`;

export const FETCHING = "Fetching. It can take a while.";

export const FETCHED = "Fetched what is new.";
