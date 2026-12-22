// What came out of a thread. The app draws this only for a message that the
// engine marks as one, with a frame that no text can make: an agent that writes
// the same words has its own name above them, and no frame.
//
// All of it is plain text. The words on top are the ones that Goober puts above
// it for the agents. The user has confirmed what follows as it stood in a field,
// so it is shown as it stood there, and nothing in it becomes a heading or a link.

import type { MergeNotice, StoredText } from "@goober/protocol";
import { Name, written } from "../identifiers/names.tsx";
import { goTo, placeOf } from "../nav/places.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { useThreads } from "../threads/data/threads.ts";
import { ThreadName } from "../threads/names.tsx";
import { openLine } from "../threads/open.ts";
import { Plain } from "./text/text.tsx";

export function MergeText({
  merge: { notice, mode, messages, title, thread_id },
  body,
  session,
  thread,
}: {
  merge: MergeNotice;
  body: StoredText | null;
  /** Where this is said. Without a thread it is the main line. */
  session: string;
  thread: string | undefined;
}) {
  const { busy, problem, run } = useAction();
  const text = written(body);
  // The title is the one that it had then. Without one it is called as everywhere
  // else, as long as it is a thread of this session.
  const threads = useThreads(session)?.threads;
  const its = title === null ? threads?.get(thread_id) : undefined;
  const name =
    threads && its ? (
      <ThreadName threads={threads} thread={its} />
    ) : (
      <Name of={title} none="A thread" />
    );
  // A note can be in another session than its thread, which the engine knows.
  const go = async () => {
    const { value } = await call("thread.get", { id: thread_id });
    if (value.session_id === session) openLine(session, thread_id, thread);
    else goTo(placeOf.thread(value.session_id, thread_id));
  };
  return (
    <div className="merge" data-mode={mode}>
      <p className="merge-title">
        {mode === "handoff" ? (
          <>This session goes on from {name}</>
        ) : (
          <>{name} came back</>
        )}
      </p>
      <p className="merge-notice" dir="auto">
        <Plain>{notice}</Plain>
      </p>
      {text !== "" && (
        <p className="as-written merge-text" dir="auto">
          <Plain>{text}</Plain>
        </p>
      )}
      <div className="merge-end">
        {mode === "full" && (
          <p className="note">
            It stands for{" "}
            {messages === 1 ? "the one message" : `all ${messages} messages`} of
            the thread. They are still in the thread.
          </p>
        )}
        <Button weight="quiet" busy={busy} onClick={() => void run(go)}>
          {mode === "full" ? "Read them there" : "Read the thread"}
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
