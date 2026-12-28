// Where a thread branched off, at its beginning. What was said before that stays
// where it was said: here are its last words and the way there.

import type { Message, Session, Thread } from "@goober/protocol";
import type { MouseEvent, ReactNode } from "react";
import { inline, textOf } from "../chat/text/inline.ts";
import { Plain } from "../chat/text/text.tsx";
import { plainName, SessionName, written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import type { Beginning } from "./data/beginnings.ts";
import type { Threads } from "./data/tree.ts";
import { nameOfThread, ThreadName } from "./names.tsx";
import { openMessage } from "./open.ts";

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
  const own = chain.at(-1);
  const name = own ? nameOfThread(threads, own) : "this thread";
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
      openMessage(message, own?.id);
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
    <section className="begins" aria-label={`What ${name} begins with`}>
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
  // In a few lines of plain text the marks have nothing to do.
  const words = text
    .slice(0, 2 * EXCERPT)
    .replace(/^[ >]*(?:`{3,}|~{3,}).*$/gm, "")
    .replace(/^#{1,6} +/gm, "");
  const short = textOf(inline(words)).replace(/\s+/g, " ").trim();
  return <Plain>{(short || text).slice(0, EXCERPT)}</Plain>;
}
