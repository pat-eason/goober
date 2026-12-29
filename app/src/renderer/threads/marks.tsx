// What threads add to a conversation: at each message the way to branch off
// there, and below it the threads that did.

import type { Message, Thread } from "@goober/protocol";
import { participantsOf } from "../chat/conversation.tsx";
import type { Line } from "../chat/data/conversation.ts";
import { outbox, useConversation, useShown } from "../chat/data/talk.ts";
import { explainUndone } from "../nav/data/problems.ts";
import { readAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, useAction } from "../settings/parts/parts.tsx";
import { WaitingDot } from "../shell/icons.tsx";
import { branch, useThreads } from "./data/threads.ts";
import { canBranch, isOver, type Threads } from "./data/tree.ts";
import { BranchIcon, stateOf, ThreadName } from "./names.tsx";
import { openThread, toLine } from "./open.ts";

/** Whether agents are shown this message, so that a thread can begin with it. */
const isSaid = ({ place, state, body }: Message): boolean =>
  place !== null && state !== "streaming" && body !== null;

/**
 * A thread from an answer goes on with whoever gave it. Without a mention the
 * lead agent answers there as everywhere, so it is in the field from the start.
 */
function mentionAuthor({ agent_id }: Message, { session_id, id }: Thread) {
  const session = readAll("sessions").get(session_id);
  if (!session) return;
  const { all, lead } = participantsOf(session, readAll("agents"));
  const author = all.find((each) => each.id === agent_id);
  if (author && author !== lead && author.handle !== "")
    outbox.begin({ session: session_id, thread: id }, `@${author.handle} `);
}

/** Begins a thread and goes there. What goes wrong is said at the window's end. */
function useBranch() {
  const { busy, run } = useAction();
  return {
    busy,
    branch: (message: Message) =>
      void run(async () => {
        try {
          const thread = await branch(message);
          mentionAuthor(message, thread);
          openThread(thread);
          announce("A new thread. It begins with everything said up to there.");
        } catch (error) {
          // There is no room beside a message to say why.
          toast({ text: explainUndone("No thread was begun.", error) });
        }
      }),
  };
}

/** Beside the other buttons of a message. */
export function BranchHere({ message }: { message: Message }) {
  const { busy, branch } = useBranch();
  const threads = useThreads(message.session_id)?.threads;
  const thread = threads?.get(message.thread_id ?? "");
  if (!isSaid(message) || !threads) return null;
  // Nothing branches off a thread that is over, or one that is as deep as can be.
  if (message.thread_id !== null) {
    if (!thread || isOver(thread.status) || !canBranch(thread.depth))
      return null;
  }
  return (
    <Button
      weight="quiet"
      busy={busy}
      aria-label="Branch from this message"
      title="Branch from here"
      onClick={() => branch(message)}
    >
      <BranchIcon />
    </Button>
  );
}

/** Below the field: from the last thing that was said. */
export function StartThread({ line }: { line: Line }) {
  const { busy, branch } = useBranch();
  const conversation = useConversation(line);
  useShown(conversation);
  const last = [...conversation.messages()].findLast(isSaid);
  if (!last) return null;
  return (
    <Button
      weight="quiet"
      busy={busy}
      title="Branch off from the last message"
      data-tour-part="thread-branch"
      data-slash="thread"
      onClick={() => branch(last)}
    >
      <BranchIcon />
      <span className="word">Start a thread</span>
    </Button>
  );
}

const byMessage = new WeakMap<Threads, Map<string | null, Thread[]>>();

/** The threads that branched off at each message. */
function branchesAt(threads: Threads): Map<string | null, Thread[]> {
  const known =
    byMessage.get(threads) ??
    Map.groupBy(threads.values(), ({ fork_message_id: id }) => id);
  byMessage.set(threads, known);
  return known;
}

/** Below a message: the threads that begin with it. */
export function Branches({
  message: { id, session_id, thread_id },
}: {
  message: Message;
}) {
  const known = useThreads(session_id);
  const here = known && branchesAt(known.threads).get(id);
  if (!known || !here) return null;
  return (
    <ul className="branches" aria-label="Threads that begin here">
      {here.map((thread) => {
        const over = isOver(thread.status);
        const doing = over ? undefined : known.doing.get(thread.id);
        return (
          <li key={thread.id}>
            <a
              className="branch"
              href={placeOf.thread(session_id, thread.id)}
              onClick={toLine(session_id, thread.id, thread_id ?? undefined)}
              data-status={thread.status}
            >
              <BranchIcon />
              <ThreadName threads={known.threads} thread={thread} />
              <span className="map-state" data-doing={doing}>
                {doing === "asking" && <WaitingDot />}
                {stateOf(thread.status, doing)}
              </span>
            </a>
          </li>
        );
      })}
    </ul>
  );
}
