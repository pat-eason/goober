// What threads are called. One without a title has its number in the session,
// which is also what the agents are told.

import type { Session, Thread, ThreadStatus } from "@goober/protocol";
import { Name, plainName, plainSession } from "../identifiers/names.tsx";
import { Icon } from "../shell/icons.tsx";
import type { Doing } from "./data/threads.ts";
import type { Threads } from "./data/tree.ts";

const numbered = (threads: Threads, id: string): string =>
  `Thread ${[...threads.keys()].indexOf(id) + 1}`;

/** As part of a sentence. */
export const nameOfThread = (threads: Threads, { id, title }: Thread): string =>
  plainName(title, numbered(threads, id));

/** The same for a line. Without a thread it is the main one. */
export const nameOfLine = (
  session: Session,
  threads: Threads,
  thread: Thread | undefined,
): string =>
  thread
    ? nameOfThread(threads, thread)
    : plainSession(session, "the main conversation");

export const ThreadName = ({
  threads,
  thread: { id, title },
}: {
  threads: Threads;
  thread: Thread;
}) => <Name of={title} none={numbered(threads, id)} />;

const STATUS: Record<ThreadStatus, string> = {
  open: "Open",
  parked: "Parked",
  merged: "Came back",
  handed_off: "New session",
  discarded: "Let go",
};

/** How it is with a line, in a word or two. Without a status it is the main one. */
export function stateOf(
  status: ThreadStatus | undefined,
  doing: Doing | undefined,
): string {
  if (doing === "asking") return "Asks you";
  if (doing === "writing") return "Writing";
  return status === undefined ? "Main" : STATUS[status];
}

/** A track that a branch leaves. */
export const BranchIcon = () => (
  <Icon>
    <path d="M2 4.500h12M4.500 4.500c3.200 0 2.200 7 6 7h2M12.500 9v5" />
  </Icon>
);
