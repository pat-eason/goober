// Where a thread branched off, at its beginning. What was said before that stays
// where it was said: here are its last words and the way there.

import type { Message, Session, Thread } from "@goober/protocol";
import type { MouseEvent, ReactNode } from "react";
import { showMessage } from "../chat/data/talk.ts";
import { Plain } from "../chat/text/text.tsx";
import { plainName, SessionName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import type { Beginning } from "./data/beginnings.ts";
import type { Threads } from "./data/tree.ts";
import { ThreadName } from "./names.tsx";

/** Enough to know which message it is. The style cuts it where it has to. */
const EXCERPT = 300;

/** Who wrote a message, as part of a sentence. */
export function useAuthor(): (message: Message) => string {
  const agents = useAll("agents");
  return ({ author, agent_id }) => {
    if (author === "agent") return plainName(agents.get(agent_id ?? "")?.name);
    if (author === "assistant") return "the assistant";
    return author === "system" ? "Goober" : "you";
  };
}

/**
 * Go to a message in the main line or in a thread. The main line stays beside a
 * thread where there is room for both, and then nothing else changes.
 */
export function goToMessage(
  session: string,
  thread: string | null,
  { id, place }: Message,
): void {
  if (place === null) return;
  const line = { session, thread: thread ?? undefined };
  const show = () => showMessage(line, { id, place });
  const main = document.querySelector(".session-body > .talk");
  // The main line on the screen can be that of another session.
  const isHere = `${location.hash}/`.startsWith(`${placeOf.session(session)}/`);
  const isSeen =
    isHere &&
    thread === null &&
    main?.checkVisibility({ visibilityProperty: true });
  const address = placeOf.thread(session, line.thread);
  if (isSeen || location.hash === address) {
    show();
    return;
  }
  // Not before it is on the screen: what is hidden cannot have the keyboard.
  window.addEventListener("hashchange", () => requestAnimationFrame(show), {
    once: true,
  });
  goTo(address);
}

export function Begins({
  session,
  threads,
  chain,
  beginnings,
}: {
  session: Session;
  threads: Threads;
  /** The thread itself and those that it is in, from the main line down. */
  chain: readonly Thread[];
  /** Of each of them. */
  beginnings: readonly (Beginning | undefined)[];
}) {
  const authorOf = useAuthor();
  const all = chain.map((thread, at): ReactNode => {
    const message = beginnings[at]?.message;
    const parent = threads.get(thread.parent_thread_id ?? "");
    const line = parent ? (
      <ThreadName threads={threads} thread={parent} />
    ) : (
      <SessionName of={session} quoted />
    );
    if (message === undefined) return null;
    if (message === null)
      return (
        <li key={thread.id} className="note">
          Nothing had been said in {line}.
        </li>
      );
    const go = (event: MouseEvent) => {
      if (event.metaKey || event.ctrlKey || event.shiftKey) return;
      event.preventDefault();
      goToMessage(session.id, thread.parent_thread_id, message);
    };
    return (
      <li key={thread.id}>
        <a
          className="begins-with"
          href={placeOf.thread(
            session.id,
            thread.parent_thread_id ?? undefined,
          )}
          title="Show it there"
          onClick={go}
        >
          <span className="note">
            {line}, up to {authorOf(message)}
          </span>
          <span className="begins-text" dir="auto">
            <Excerpt of={message} />
          </span>
        </a>
      </li>
    );
  });
  const before = all.slice(0, -1);
  return (
    <section className="begins" aria-label="What this thread begins with">
      <p className="note">It begins with everything said up to this:</p>
      {before.length > 0 && (
        <details>
          <summary className="note">
            {before.length === 1
              ? "And what that thread began with"
              : `And what those ${before.length} threads began with`}
          </summary>
          <ol>{before}</ol>
        </details>
      )}
      <ol>{all.at(-1)}</ol>
    </section>
  );
}

function Excerpt({ of: { body, merge } }: { of: Message }) {
  if (body === "purged") return <i>What was said here was deleted for good.</i>;
  const text = written(body).trim();
  if (text === "" && merge)
    return <i>What came back from {plainName(merge.title, "a thread")}</i>;
  const short = text.slice(0, EXCERPT).replace(/\s+/g, " ");
  return <Plain>{short}</Plain>;
}
