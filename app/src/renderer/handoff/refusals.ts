// Why nothing can be handed off, or why nothing was started: one sentence for the
// person who wants to, and one way on from there. By the codes of
// docs/PROTOCOL.md, which nobody ever sees.

import { explainCode, isKnown } from "../nav/data/problems.ts";
import { nameOf } from "../tools/names.ts";

/**
 * What the button beside the sentence does.
 *
 * - `edit`: write in the text.
 * - `look`: ask once more.
 * - `other_tool`: use the other tool, which is there.
 * - `tools`: the page of the settings that says how to get or update one.
 * - `project`, `project_settings`: the pages of the project.
 * - `open_session`: open the session again.
 * - `without_thread`: the same text, handed off from the session itself.
 * - `edit_document`: write in the plan document.
 * - `without_document`: leave it out, and take what was there before.
 * - `check`: the tasks, which have to be looked at again.
 */
export type Way =
  | "edit"
  | "look"
  | "other_tool"
  | "tools"
  | "project"
  | "project_settings"
  | "open_session"
  | "without_thread"
  | "edit_document"
  | "without_document"
  | "check";

export interface Refusal {
  words: string;
  way: Way;
}

/** What a sentence can take in. */
export interface About {
  /** The tool that was asked for. Undefined when the engine chose one. */
  tool: string | undefined;
  /** Another one that Goober can start on this Mac. */
  other: string | undefined;
}

/** About the tool. With another one there, that is the shorter way. */
const ABOUT_TOOL: Readonly<Record<string, (name: string) => string>> = {
  coding_tool_unknown: (name) => `Goober can't start ${name}.`,
  coding_tool_not_found: (name) => `Goober doesn't find ${name} on this Mac.`,
  coding_tool_silent: (name) =>
    `Goober asked ${name} for its version and got no answer.`,
  coding_tool_too_old: (name) =>
    `This version of ${name} is too old for Goober.`,
  codex_version_unsupported: (name) =>
    `This version of ${name} doesn't take what Goober gives it. An update helps.`,
};

/** Where it goes on from the others. For one that isn't here, that is `look`. */
const WAYS: Readonly<Record<string, Way>> = {
  // The text.
  handoff_empty: "edit",
  handoff_too_large: "edit",
  document_too_large: "edit_document",
  document_empty: "edit_document",
  document_archived: "without_document",
  document_moved: "without_document",
  document_not_found: "without_document",

  // The folder.
  project_has_no_folder: "project",
  folder_needed: "project",
  repository_not_in_project: "project",
  folder_not_in_project: "project",
  workspace_not_ready: "project",
  folder_not_found: "project",
  folder_changed: "project",
  workspace_git_changed: "project",
  workspace_git_unknown: "project",

  // Where it is handed off from.
  session_not_found: "project",
  session_not_open: "open_session",
  project_closed: "project_settings",
  thread_not_found: "without_thread",
  thread_parked: "without_thread",
  thread_closed: "without_thread",

  // The tasks.
  confirmation_not_found: "check",
  confirmation_other_session: "check",
  tasks_changed: "check",
};

/** Where the rest of the app says it in a way that doesn't fit here. */
const HERE: Readonly<Record<string, string>> = {
  handoff_too_large:
    "This is more than a coding tool can be started with. There is room for about 63 KB, so make the text shorter.",
  document_archived:
    "This plan document is in the archive, so nothing can be handed off with it.",
  document_moved:
    "This plan document is in another plan by now, so it can't be handed off from here.",
  folder_not_found: "The folder of this project isn't where it was.",
  folder_not_a_folder:
    "There is a file where the folder of this project should be.",
  folder_not_readable:
    "Goober can't open the folder of this project. macOS may have to allow it first, in System Settings, Privacy & Security.",
  folder_unreadable:
    "Goober can't open the folder of this project. macOS may have to allow it first, in System Settings, Privacy & Security.",
  folder_changed: "The folder of this project was moved or replaced.",
  workspace_git_changed:
    "The git files in this folder lead to another repository now, so Goober can't tell which branch the coding agent would work on.",
  workspace_git_unknown:
    "This folder is in a repository that doesn't know it, so Goober can't tell which branch the coding agent would work on.",
  session_not_open:
    "This session is closed, so nothing can be handed off from it.",
  project_closed: "This project is closed, so nothing can be started in it.",
  thread_not_found: "The thread that this text came from isn't there any more.",
  thread_parked: "The thread that this text came from is parked.",
  thread_closed: "The thread that this text came from is over.",
  size_out_of_range:
    "There is too little room for a terminal. Make the window larger, then press the button again.",
  no_click: "This takes a click of yours. Press the button once more.",
  login_shell_silent:
    "Your login shell didn't finish starting, so Goober couldn't look for a coding tool. Open a new terminal window to see what it waits for.",
  internal: "Something went wrong in Goober's engine.",
};

/** The engine is newer than this window, or has met what nobody thought of. */
const NO_WORDS =
  "Goober's engine won't start this and gives a reason that this window has no words for. Quit Goober and open it again.";

export function refusalOf(code: string, { tool, other }: About): Refusal {
  const about = own(ABOUT_TOOL, code);
  if (about !== undefined) {
    // It is there and gave no answer, so there is nothing to get or to update.
    const alone = code === "coding_tool_silent" ? "look" : "tools";
    return {
      words: about(tool === undefined ? "the coding tool" : nameOf(tool)),
      way: other === undefined ? alone : "other_tool",
    };
  }
  return {
    words: own(HERE, code) ?? (isKnown(code) ? explainCode(code) : NO_WORDS),
    way: own(WAYS, code) ?? "look",
  };
}

/** The code comes from the engine, and could be the name of anything. */
const own = <T>(all: Readonly<Record<string, T>>, code: string) =>
  Object.hasOwn(all, code) ? all[code] : undefined;

/** When there is no coding tool at all, whichever was asked for. */
export const NO_TOOL: Refusal = {
  words: "There is no coding tool on this Mac that Goober can start.",
  way: "tools",
};
