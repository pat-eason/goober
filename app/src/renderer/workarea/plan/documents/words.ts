// What Goober says around the documents of a plan. For the user it is "the plan", and
// a "document" only where there are several of them.

import type { AgentFiles, PlanDocumentMarks } from "@goober/protocol";
import { AFTER_READING } from "../../../reading/words.ts";
import { counted } from "../../../workspaces/words.ts";
import type { What } from "./data/asked.ts";

export const NOUNS = ["document", "documents"] as const;

export const DOCUMENTS = {
  title: "Documents",
  /** For a screen reader, where the text itself is the heading. */
  one: "Plan document",
  looking: "Looking for the plan.",
  lookingFor: "Looking for this document.",
  /** With one in the archive there was something, so nobody looks for it. */
  bare: (hasArchive: boolean) =>
    hasArchive
      ? "What was written down is in the archive, below."
      : "Nothing is written down yet.",
  empty: (name: string, hasArchive: boolean) =>
    `${name} can turn this conversation into a ${hasArchive ? "new plan" : "plan"}. You read it here, change what you want and hand it off.`,
  /** Nobody has said a word yet, or nobody can write one. */
  untouched:
    "Talk about what you want to build first. Then an agent can turn that into a plan here.",
  byHand: (hasArchive: boolean) =>
    `You can write ${hasArchive ? "a new plan" : "the plan"} here and hand it off.`,
  emptyClosed: "Nothing was written down in this plan.",
  nothing: "There is nothing in it yet.",
  wentOn: "More was said or decided since this was written.",
  gone: "This document isn't there any more.",
  /** Beside one in a list, when others have written in it. */
  isNew: "New",
  hasNews: "Changed since you looked",
  whatIsNew: "See what is new",
  closed: "The session is closed, so this can only be read.",
  own: "Write it yourself",
  add: "New document",
  more: "More for the plan",
  back: "Back to the plan",
  edit: "Edit",
  headings: "Headings",
} as const;

/** "about 2 KB", for how much there is to read. */
export function sizeOf(bytes: number): string {
  if (bytes === 0) return "empty";
  if (bytes < 1024) return "under 1 KB";
  return `${Math.round(bytes / 1024).toLocaleString("en")} KB`;
}

export const versionOf = (version: number): string => `Version ${version}`;

/** What whoever wrote it had seen before. Undefined when there is nothing to say. */
export function markWords({
  read_files,
  read_web,
  outside,
}: PlanDocumentMarks): string | undefined {
  if (read_files && !read_web && !outside) return AFTER_READING.slice(0, -1);
  const seen = [read_files && "files", read_web && "web pages"].filter(Boolean);
  const after =
    seen.length > 0 && `Written after reading ${seen.join(" and ")}`;
  if (!outside) return after || undefined;
  const tool = "has words of a connected tool";
  return after ? `${after}, and ${tool}` : `It ${tool}`;
}

// Asking an agent ----------------------------------------------------------------

const DOING: Readonly<Record<What, string>> = {
  write: "write the plan",
  update: "bring it up to date",
};

export const ASK = {
  button: (name: string, what: What) => `Ask ${name} to ${DOING[what]}`,
  others: "Ask another agent",
  /** Below the button, so it is known before the click. */
  sends: (name: string) =>
    `This sends a message in the conversation, and ${name} answers there as always.`,
  lets: (name: string) =>
    `It also lets ${name} read and write plan documents from now on.`,
  where: (name: string) => `You can turn that off on ${name}'s page.`,
  letsWhom:
    "Whoever you ask can read and write plan documents from now on. You can turn that off on the agent's page.",
  sending: "Your message is on its way.",
  inLine: "Your message waits for its turn in the conversation.",
  notSent: "Not sent.",
  again: "Ask again",
  answered: (name: string) =>
    `${name} answered, and wrote nothing down. The answer is in the conversation.`,
  brokeOff: (name: string) =>
    `The answer of ${name} broke off before anything was written down.`,
  somebody: "The agent",
  orYou: "You can write it yourself meanwhile.",
  toConversation: "Go to the conversation",
  changeModel: "Change the model",
  tryAgain: "Try again",
} as const;

/** Why this agent can't be asked, in the words that the chat has for it. */
export const whyNobodyWrites = (
  name: string,
  { why_not }: Pick<AgentFiles, "why_not">,
): string =>
  why_not === "refused"
    ? `${name} can't write the plan. Its model refused when it was offered to look something up, so it can only answer.`
    : `${name} can't write the plan. Its provider doesn't offer that for this model.`;

// Writing ------------------------------------------------------------------------

export const EDITOR = {
  heading: "Writing in the plan",
  title: "Title",
  text: "Text of the plan",
  placeholder: "What should be built, and why",
  done: "Done",
  hint: "Saved as you write. Escape or Command-Return when you are done.",
  notSaved: "Not saved.",
  lost: "There is no connection to Goober's engine right now. What you write stays here, and is saved once there is one.",
  discard: "Discard what I wrote",
  renewed: "changed this just now, and you see the new text.",
  /** By the user, in another window or with another program. */
  renewedElsewhere:
    "This was changed somewhere else just now, and you see the new text.",
} as const;

export const CONFLICT = {
  title: "changed this while you were writing.",
  elsewhere: "This was changed somewhere else while you were writing.",
  what: "Both texts are safe. Say which one counts. The other one stays under Versions.",
  mine: "Keep mine",
  /** `name` is that of an agent. The others have none to call the text by. */
  theirs: (name: string | undefined) =>
    name === undefined ? "Take the other one" : `Take ${name}'s`,
  both: "Show both",
  hide: "Hide",
  compare: "What is different",
  /** Beside the lines, in words and not only as a color. */
  onlyMine: "Only in yours",
  onlyTheirs: (name: string | undefined) =>
    name === undefined ? "Only in the other one" : `Only in ${name}'s`,
  took: (name: string | undefined) =>
    `${name === undefined ? "The other text" : `${name}'s text`} is here now. Yours stays under Versions.`,
} as const;

// What is new -----------------------------------------------------------------------

/** Above lines that are only in one of two texts. The name comes after it. */
export const WHOSE = {
  added: "New, by",
  removed: "Gone, written by",
  taken: ", taken by you",
} as const;

export const NEWS = {
  since: (version: number) => `New since version ${version}`,
  /** The user never said that they have read any. */
  first: "Changed since the first version",
  counts: (added: number, removed: number) =>
    [
      added > 0 && `${counted(added, "new line", "new lines")}`,
      removed > 0 && `${counted(removed, "line gone", "lines gone")}`,
    ]
      .filter(Boolean)
      .join(", "),
  same: (version: number) => `The text is the same as in version ${version}.`,
  title: "The title was",
  read: "Mark as read",
  why: "Then you see here only what is new after this version.",
  isRead: "Marked as read.",
  back: "Take this back",
} as const;

export const SUGGESTED = {
  title: "suggests a change",
  /** An agent and the assistant change what they wrote without asking. */
  yours: "It touches what you wrote, so nothing changes until you take it.",
  outside: "Nothing changes until you take it.",
  over: "The text has changed since, so this doesn't fit any more.",
  added: "Would be new",
  removed: "Would be gone",
  take: "Take it",
  leave: "Leave it",
  took: (version: number) => `Taken. The text is version ${version} now.`,
  left: "Left out. The text is as it was.",
  notTaken: "Not taken.",
} as const;

export const VERSIONS = {
  title: "Versions",
  looking: "Looking for the versions.",
  one: (from: number, last: number) =>
    from === last ? `Version ${last}` : `Versions ${from} to ${last}`,
  backTo: (version: number) => `back to version ${version}`,
  taken: "taken by you",
  now: "the text above",
  first: "It began with this.",
  same: "The text stayed the same.",
  each: "Show each version",
  goBack: "Go back to this version",
  isBack: (from: number, version: number) =>
    `The text of version ${from} is back. That is version ${version} now.`,
  notBack: "Not changed.",
  more: "Show earlier ones",
} as const;

// Where it is -----------------------------------------------------------------------

export const PLACE = {
  what: "Move to another plan",
  archive: "Archive",
  isArchived: (title: string) => `"${title}" is in the archive.`,
  unarchive: "Take out of the archive",
  isBack: (title: string) => `"${title}" is in the plan again.`,
  archived: "In the archive",
  isIn: (title: string, plan: string | undefined) =>
    plan === undefined
      ? `"${title}" is in no plan now.`
      : `"${title}" is in the plan of ${plan} now.`,
  delete: "Delete for good...",
  asks: (title: string) => `Delete "${title}" for good?`,
  goes: (versions: number) =>
    versions === 1
      ? "Its text goes, and so does every change that was suggested for it."
      : `Its text goes with all ${versions.toLocaleString("en")} versions, and so does every change that was suggested for it.`,
  stays:
    "What was said about it in the conversation stays, and so does an instruction that a coding tool got from it.",
  deletes: "Delete for good",
  isGone: "Deleted for good, with every earlier version.",
  isNotOver: (why: string) =>
    `Not finished yet, because ${why}. Nothing shows it any more, and Goober keeps trying.`,
} as const;

// In the conversation ------------------------------------------------------------

export const WROTE = {
  gone: "The plan document for this was deleted.",
} as const;

/** Beside the title of a document that a reply wrote in. */
export const wroteIn = (version: number | null): string =>
  version === null
    ? "Suggests a change to this plan"
    : version === 1
      ? "New plan"
      : `Plan, now version ${version}`;

// On the page of an agent ----------------------------------------------------------

export const SWITCH = {
  name: (name: string) => `Let ${name} write plan documents`,
  on: (name: string, company: string) =>
    `On. While ${name} answers in a session, it can read and write the documents of that session's plan. What it reads is sent to ${company}. What you wrote yourself it can only suggest to change.`,
  cant: (name: string) =>
    `${name} can't use this with its model right now, so it makes no difference.`,
  off: (name: string) =>
    `Off. ${name} gets nothing of a plan document, and writes none.`,
} as const;
