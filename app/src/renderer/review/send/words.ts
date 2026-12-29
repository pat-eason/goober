// What is said before something is sent to a coding tool or to an agent, and after
// that. `who` is what they are called: for a tool see tools/names.ts.

import type {
  ReviewByHand,
  ReviewHow,
  ReviewKey,
  ReviewPreview,
  ReviewReason,
  ReviewThread,
} from "@goober/protocol";
import {
  BEHIND,
  COMPANIES,
  isPlan,
  providerName,
  yourPlan,
} from "../../settings/providers.ts";
import { unhidden } from "../../shell/hidden.ts";
import { counted } from "../../workspaces/words.ts";
import { linesOf, waitsFor } from "../words.ts";

const number = (it: number): string => it.toLocaleString("en");

export const comments = (count: number): string =>
  counted(count, "comment", "comments");

// The buttons that lead to the last look ------------------------------------------

export const sendTo = (count: number, who: string): string =>
  `Send ${comments(count)} to ${who}`;
/** Where there is less room. */
export const sendThem = (count: number): string => `Send ${comments(count)}`;

// The last look -------------------------------------------------------------------

/** What Send does. For somebody who has never seen it happen. */
export const HOW: Readonly<
  Record<Exclude<ReviewHow, "by_hand" | "asks">, (who: string) => string>
> = {
  now: (who) =>
    `${who} has finished its turn. It goes on with this, in the same conversation.`,
  waits: (who) =>
    `${who} is at work. This goes to it when it has finished a turn without an error, and you can cancel until then.`,
  resumes: (who) =>
    `${who} isn't running. Goober starts it again in the same conversation, with this.`,
  starts: (who) => `Goober starts ${who} in this folder, with this.`,
};

/** The same for somebody in the session, with who gets to read it because of that. */
export const asks = (who: string, { title, agents }: ReviewThread): string => {
  const places = new Set(agents.map(({ provider }) => placeOf(provider)));
  return `${who} answers in a new thread of this session, “${title}”. This goes to ${together.format(places)}, with what was said in the session so far.`;
};

const together = new Intl.ListFormat("en");

/** Such as "Anthropic, on your Claude plan". */
const placeOf = (provider: string): string =>
  isPlan(provider)
    ? `${COMPANIES[BEHIND[provider]]} on ${yourPlan(provider)}`
    : providerName(provider);

/** The same for one that was opened and never asked anything. */
export const BEGINS: Readonly<
  Partial<Record<ReviewHow, (who: string) => string>>
> = {
  now: (who) =>
    `${who} is open and hasn't been asked anything yet. It begins with this.`,
  resumes: (who) =>
    `${who} isn't running, and hasn't been asked anything yet. Goober starts it again, with this.`,
};

/** The same when there is more to say about it than that. */
export const STUCK: Readonly<
  Partial<Record<ReviewReason, (who: string) => string>>
> = {
  interrupted: (who) =>
    `${who} was interrupted, so it may not have finished what it was doing. It goes on with this instead.`,
  needs_you: (who) =>
    `${who} asks you something. This goes to it when it has finished after that without an error, and you can cancel until then.`,
  errored: (who) =>
    `${who} stopped with an error. This waits until it has finished a turn without one, and you can cancel until then.`,
  background_work: (who) =>
    `Something that ${who} started still runs. This waits until that has ended, and you can cancel until then.`,
};

/** Its program ends for a moment, and what is in its field ends with that. */
export const TYPED =
  "Anything you have typed in its terminal and not sent is lost.";

export const BY_HAND: Readonly<Record<ReviewByHand, (who: string) => string>> =
  {
    cannot_park: (who) =>
      `Goober can't send this while ${who} is open, because it doesn't say what is still running. Close its terminal and resume it here, or paste the text into it yourself.`,
    conversation_unknown: (who) =>
      `Goober can't send this, because it isn't certain which conversation ${who} is in. Paste the text into its terminal yourself.`,
  };

const capital = (words: string) =>
  words.charAt(0).toUpperCase() + words.slice(1);

export const LOOK = {
  lead: "This is all of it, word for word.",
  /** For a text of the user's. */
  leadNote: "This is all of it, word for word. You can change it.",
  leaveOut: "Leave out",
  /** The same for a screen reader. They are numbered in the text. */
  leaveOutOf: (nth: number) => `Leave out comment ${number(nth)}`,
  putBack: "Put back",
  to: "Send to",
  anew: (who: string) => `${capital(who)}, new conversation`,
  /** Somebody in the session that the user is in. */
  inThread: (who: string) => `${who}, new thread in this session`,
  /** What the tab of a conversation says, if that is more than the tool. */
  titled: (title: string) => `“${title}”`,
  goesTo: (who: string, title: string | undefined) =>
    `To ${who}${title === undefined ? "" : `, “${title}”`}`,
  /** `when` is a time, such as "2:46 pm". */
  goOn: (when: string) => `last used ${when}`,
  runs: (when: string) => `started ${when}`,
  /** Nobody else gets it before the user says so. */
  gone: "This can't go where you were sending it any more. Choose who gets it.",
  elsewhere: (who: string) =>
    `${who} is in another conversation now. This goes to that one.`,
  asking: "Putting it together…",
  send: "Send",
  sendLater: "Send when it has finished",
  cancel: "Cancel",
  close: "Close",
  copy: "Copy the exact text",
  notCopied: "Nothing was copied. Press it again.",
  copiedOld: "Something changed, so what you copied is old. Copy it again.",
  open: "Open terminal",
  openThread: "Open thread",
  edit: "Your text",
  /** Before the text as it goes, when that isn't what is in the field. */
  writtenOut:
    "Some of these characters could do something in the tool, or can't be seen. They are written out, so this is what goes:",
  early: "That was too soon to count, so nothing was sent. Press it again.",
  changed: "Something changed, so nothing was sent. Look at it again.",
} as const;

/** Why the text says of some that their lines are left out. */
export const noQuotes = (count: number): string =>
  `${comments(count)} ${count === 1 ? "goes" : "go"} without a quote, because the file may contain secrets.`;

/** More of them than this are only counted. */
const KEYS_NAMED = 3;

/** For lines that look like they have a key in them. It keeps nobody from sending. */
export const keysIn = (keys: readonly ReviewKey[], who: string): string => {
  const named = keys.slice(0, KEYS_NAMED).map(whereIs);
  const more = keys.length - named.length;
  if (more > 0) named.push(`${number(more)} more`);
  const where = named.join(", ");
  return `This looks like it has a key in it: ${where}. Don't send it if ${who} shouldn't have that.`;
};

const whereIs = ({ from, path, side, line }: ReviewKey): string => {
  if (path === null) return `line ${number(line)} of your text`;
  const name = unhidden(path.slice(path.lastIndexOf("/") + 1), "");
  const lines = lower(linesOf({ side, start_line: line, end_line: line }));
  const there = `${lines} of ${name}`;
  return from === "user" ? `your comment on ${there}` : there;
};

/** More than a coding tool gets in one go. */
export const tooMuch = (
  who: string,
  { size, limit }: Pick<ReviewPreview, "size" | "limit">,
  isComments: boolean,
): string =>
  `This is ${number(Math.ceil((size / limit - 1) * 100))}% more than ${who} can get at once. ${isComments ? "Leave some of it out, and send that after this." : "Make it shorter."}`;

export const leftOutCount = (count: number): string =>
  `${comments(count)} left out. ${count === 1 ? "It stays" : "They stay"} here, not sent yet.`;

// After it --------------------------------------------------------------------------

export const NOTHING_TO_SEND = "There is nothing to send.";

export const SENT = {
  now: (who: string) => `Sent to ${who}.`,
  waits: (who: string, reason: ReviewReason | null) =>
    reason === null
      ? `Goes to ${who} when it has finished.`
      : `${waitsFor(reason, who)}.`,
  copied: "Copied. Paste it into the terminal.",
  canceled: "Canceled. Nothing was sent.",
} as const;

/** What the whole text waits for. A note of the user's has no comments. */
export const waitingWords = (
  count: number,
  reason: ReviewReason | null,
  who: string,
  text = "Your text",
): string => {
  const words = lower(waitsFor(reason, who));
  if (count === 0) return `${text} ${words}.`;
  return `${comments(count)} ${count === 1 ? words : ofSeveral(words)}.`;
};

const lower = (words: string): string =>
  words.charAt(0).toLowerCase() + words.slice(1);
/** One goes or waits, and two go or wait. */
const ofSeveral = (words: string): string =>
  words.replace(/^goes/, "go").replace(/^waits/, "wait");

/** Nobody knows whether the tool has read it. */
export const unheardWords = (count: number, who: string): string =>
  `${who} ended right after it got ${comments(count)}, so it may not have read ${count === 1 ? "it" : "them"}.`;

/** Of what didn't go. Comments are to be sent again, and so is a note's text. */
export const backWords = (
  count: number,
  reason: ReviewReason | null,
  who: string,
): string => {
  const why =
    reason === "conversation_changed"
      ? `${who} is in another conversation now`
      : "Goober was restarted";
  if (count === 0)
    return `Your text wasn't sent, because ${why}. It is still here.`;
  return `${comments(count)} ${count === 1 ? "wasn't" : "weren't"} sent, because ${why}.`;
};

export const WAITS = {
  cancel: "Cancel",
  now: "Send it now",
  /** To the last look, with all of them as they were before. */
  back: "Send again",
  lookAgain: "Look at it again",
  delete: "Delete",
  /** What the page says above a text that didn't go. */
  note: "Send your text",
} as const;
