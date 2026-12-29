// What is said about comments on lines of files. `who` is what the coding tool or the
// agent is called: for a tool see tools/names.ts.

import {
  REVIEW_LIMITS,
  type ReviewComment,
  type ReviewPlace,
  type ReviewReason,
  type ReviewSend,
} from "@goober/protocol";
import { explainBlock } from "../nav/data/problems.ts";

const number = (it: number): string => it.toLocaleString("en");

/** For when nobody knows which tool it is. */
export const SOME_TOOL = "your coding tool";

// A comment ----------------------------------------------------------------------

type Lines = Pick<ReviewPlace, "side" | "start_line" | "end_line">;

/** Which lines a comment is about: "Line 12", "Removed lines 3 to 5". */
export function linesOf({ side, start_line, end_line }: Lines): string {
  const isOne = start_line === end_line;
  const which = isOne
    ? `ine ${number(start_line)}`
    : `ines ${number(start_line)} to ${number(end_line)}`;
  return side === "old" ? `Removed l${which}` : `L${which}`;
}

export const commentOn = (place: Lines): string => {
  const lines = linesOf(place);
  return `Comment on ${lines.charAt(0).toLowerCase()}${lines.slice(1)}`;
};

export const FIELD = {
  add: "Add comment",
  save: "Save",
  delete: "Delete",
  /** Whoever stops in the middle has to know that nothing is lost. */
  draft: "Kept as you type. Not sent yet.",
  notKept: "Goober couldn't store this yet.",
} as const;

/** While it is written, and for as long as it is there. */
export const NO_QUOTE =
  "This file may contain secrets, so what the line says is left out.";

export const tooLong = (length: number): string =>
  `This is ${number(length - REVIEW_LIMITS.body)} characters too long. A comment can have ${number(REVIEW_LIMITS.body)}.`;

export const CARD = {
  /** Only while nobody else has it. */
  edit: "Edit",
  delete: "Delete",
  done: "Done",
  reopen: "Not done",
  /** Write another one about the same lines. */
  followUp: "Follow up",
} as const;

/** What a text waits for that has been sent and hasn't gone yet. */
const WAITS: Readonly<Record<ReviewReason | "turn", (who: string) => string>> =
  {
    turn: (who) => `Goes when ${who} has finished`,
    needs_you: (who) => `Waits, because ${who} asks you something`,
    interrupted: (who) => `Waits, because ${who} was interrupted`,
    errored: (who) => `Waits, because ${who} stopped with an error`,
    background_work: (who) =>
      `Waits, because something that ${who} started still runs`,
    background_unknown: (who) =>
      `Waits, because ${who} doesn't say what still runs`,
    run_ended: (who) => `Waits, because ${who} has ended`,
    reopened: (who) => `Waits, because ${who} was closed and opened again`,
    not_taken: (who) => `Waits, because ${who} didn't take it`,
    folder_changed: (who) =>
      `Waits, because the folder that ${who} works in was moved or replaced`,
    engine_restarted: () => "Not sent, because Goober was restarted",
    conversation_changed: (who) =>
      `Not sent, because ${who} is in another conversation now`,
    content_purged: () => "Not sent, because something in it was deleted",
  };

/** After these it goes only when the user says so again. */
export const NEEDS_A_WORD: readonly unknown[] = [
  "interrupted",
  "run_ended",
  "reopened",
  "not_taken",
  "folder_changed",
];

/** Those of what came back to the user. */
const CAME_BACK: readonly unknown[] = [
  "engine_restarted",
  "conversation_changed",
  "content_purged",
];

export const waitsFor = (reason: ReviewReason | null, who: string): string =>
  (WAITS[reason ?? "turn"] ?? WAITS.turn)(who);

/** How a comment stands with the tool. It never says that something is right. */
export function stateOf(
  { state }: Pick<ReviewComment, "state">,
  send: Pick<ReviewSend, "via" | "reason"> | undefined,
  who: string = SOME_TOOL,
): string {
  switch (state) {
    case "draft":
      return send && CAME_BACK.includes(send.reason)
        ? waitsFor(send.reason, who)
        : "Not sent yet";
    case "queued":
      return waitsFor(send?.reason ?? null, who);
    case "sent":
      if (send?.reason === "run_ended") return `${who} may not have read it`;
      return send?.via === "copied" ? `Copied for ${who}` : `Sent to ${who}`;
    case "answered":
      return send?.via === "chat"
        ? `${who} has answered`
        : `${who} has finished. Check it.`;
    case "done":
      return "Done";
  }
}

/** Undefined while its lines are what they were, and while nobody can say. */
export function noteOnLines({
  lines,
  place: { start_line, end_line },
}: Pick<ReviewComment, "lines" | "place">): string | undefined {
  if (lines === "file_missing") return "The file is gone";
  if (lines !== "changed") return undefined;
  return start_line === end_line
    ? "The line has changed"
    : "The lines have changed";
}

/** Before what they said when the comment was written. */
export const linesSaid = ({ start_line, end_line }: Lines): string =>
  start_line === end_line ? "The line said:" : "The lines said:";

/** `keeps` is what the tool is called that has got it, or who has it in a thread. */
export function deleted(keeps: string | undefined, inThread: boolean): string {
  if (keeps === undefined) return "Comment deleted.";
  return inThread
    ? `Comment deleted here. It is still in the thread with ${keeps}.`
    : `Comment deleted here. ${keeps} keeps what it was sent.`;
}
export const SPLIT =
  "This comment was changed in another window. What you wrote here is now a comment of its own.";
export const stillThere = (blocked_by: string | null): string =>
  `The comment is deleted. Goober still has to clear it from its own files, because ${explainBlock(blocked_by)}. It keeps trying.`;

// All of them, in the drawer ------------------------------------------------------

export const LIST = {
  title: "Comments",
  /** For a screen reader. */
  keys: "Return goes to a comment, and D marks one that was sent as done.",
} as const;

export const GROUPS = {
  drafts: "Comments to send",
  waiting: "Waiting",
  sent: "Sent",
  done: "Done",
} as const;

export const doneCount = (count: number, isShown: boolean): string =>
  `${isShown ? "Hide" : "Show"} ${number(count)} done`;
