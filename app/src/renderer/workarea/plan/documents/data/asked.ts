// An agent is asked for the plan with an ordinary message, in the session's own
// conversation. So nothing about it is kept anywhere else: what the page of the plan
// says is read from what was said there. It is the same after a restart, and when the
// user has sent the same words by hand.

import type { Burst, Message } from "@goober/protocol";
import { written } from "../../../../identifiers/names.tsx";

/** What is sent. It is Goober's, and has nothing of a document or a name in it. */
export const ASKS = {
  write:
    "Write down what we have decided so far as a plan document: the goal, the decisions with their reasons, and what is still open.",
  update: "Bring the plan up to date with what we have decided since.",
} as const;

export type What = keyof typeof ASKS;

/** Whoever isn't asked without being named is named. */
export const askText = (what: What, handle: string | undefined): string =>
  handle === undefined ? ASKS[what] : `@${handle} ${ASKS[what]}`;

const isAsk = (text: string): boolean => {
  const words = text.replace(/^@\S+ /, "");
  return Object.values<string>(ASKS).includes(words);
};

const isByUser = ({ author, body, merge }: Message): boolean =>
  author === "user" && body !== null && !merge;

/** What the user decided and what came out of a thread are for the plan as well. */
const addsToIt = (message: Message): boolean =>
  !asksForIt(message) &&
  (isByUser(message) || !!message.decision || !!message.merge);

const asksForIt = (message: Message): boolean =>
  isByUser(message) && isAsk(written(message.body));

/** Something was written. What only waits for the user is nothing new to read. */
const wrote = ({ documents = [] }: Message): boolean =>
  documents.some(({ version }) => version !== null);

export type Asking =
  /** Nobody was asked, or that is done. */
  | { is: "over" }
  /** The engine doesn't have it yet, or has refused it. */
  | { is: "sending" }
  | { is: "not sent"; key: string; code: string }
  /** Something else goes on first. */
  | { is: "in line" }
  | {
      is: "going on";
      burst: Burst;
      /** When the user asked. What is written after that comes of it. */
      since: number;
    }
  /** The engine has to know something of the user before it goes on. */
  | { is: "question"; burst: Burst }
  /** There is an answer, or the beginning of one, and nothing was written. */
  | { is: "without"; answer: Message };

interface Talk {
  /** What was said, the oldest first. */
  messages: Iterable<Message>;
  waiting: readonly Message[];
  burst: Burst | undefined;
  unsent: readonly {
    key: string;
    text: string;
    state: "sending" | "unsure" | "failed";
    code?: string;
  }[];
}

export function askingIn({ messages, waiting, burst, unsent }: Talk): Asking {
  const mine = unsent.findLast(({ text }) => isAsk(text));
  if (mine !== undefined)
    return mine.state === "failed"
      ? { is: "not sent", key: mine.key, code: mine.code ?? "internal" }
      : { is: "sending" };
  if (waiting.some(asksForIt)) return { is: "in line" };
  // Only the last thing that the user said. After that they talk about something
  // else, and an old answer is nothing to tell them of.
  const all = [...messages];
  const at = all.findLastIndex(isByUser);
  const last = all[at];
  if (last === undefined || !asksForIt(last)) return { is: "over" };
  if (burst?.message_id === last.id)
    return burst.question
      ? { is: "question", burst }
      : { is: "going on", burst, since: last.created_at };
  const answers = all.slice(at + 1).filter(({ author }) => author === "agent");
  const answer = answers.at(-1);
  if (answer === undefined || answers.some(wrote)) return { is: "over" };
  return { is: "without", answer };
}

/**
 * Whether something was said or decided since an agent wrote in one of these the last
 * time, or since they were made. `messages` can begin later than that.
 */
export function wentOn(
  messages: Iterable<Message>,
  documents: readonly { id: string; created_at: number }[],
): boolean {
  if (documents.length === 0) return false;
  const all = [...messages];
  const ids = new Set(documents.map(({ id }) => id));
  const isAbout = ({ documents = [] }: Message) =>
    documents.some(({ id }) => ids.has(id));
  const at = all.findLastIndex(isAbout);
  const made = Math.max(...documents.map(({ created_at }) => created_at));
  return all
    .slice(at + 1)
    .some((message) => addsToIt(message) && message.created_at > made);
}
