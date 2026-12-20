// Ending a thread without a result.

import type { MergePreview, Session, Thread } from "@goober/protocol";
import { useEffect, useState } from "react";
import { explain } from "../../nav/data/problems.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import { toast } from "../../settings/parts/messages.ts";
import { Problem } from "../../settings/parts/parts.tsx";
import { call } from "../../shell/engine.ts";
import { put } from "../data/threads.ts";
import type { Threads } from "../data/tree.ts";
import { nameOfLine, nameOfThread } from "../names.tsx";
import { Facts } from "./form.tsx";

/**
 * It asks first, because the engine has no way back from this yet. Once there is
 * one, the message at the end is the place for it: `toast` takes an `undo`.
 */
export function LetGo({
  session,
  threads,
  thread,
  close,
}: {
  session: Session;
  threads: Threads;
  thread: Thread;
  close: () => void;
}) {
  const { id } = thread;
  const [preview, setPreview] = useState<MergePreview>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let wanted = true;
    call("thread.merge.preview", { id }).then(
      ({ value }) => wanted && setPreview(value),
      (error) => wanted && setProblem(explain(error)),
    );
    return () => {
      wanted = false;
    };
  }, [id]);
  const name = nameOfThread(threads, thread);
  const into = preview?.into;
  const to = nameOfLine(
    session,
    threads,
    into ? (threads.get(into.id) ?? into) : undefined,
  );
  return (
    <Confirm
      title={`Let ${name} go?`}
      action="Let it go"
      run={async () => {
        put(await call("thread.discard", { id }));
        toast({ text: `You let ${name} go. Nothing from it went back.` });
      }}
      close={close}
    >
      <p>
        Nothing from it goes back to {to}, and nothing more can be said in it.
        What was said stays, and you can still read it.
      </p>
      {preview && (
        <Facts
          session={session}
          threads={threads}
          thread={thread}
          preview={{ ...preview, rerouted: false }}
          to={to}
        />
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
      <p className="soft">This can't be undone.</p>
    </Confirm>
  );
}
