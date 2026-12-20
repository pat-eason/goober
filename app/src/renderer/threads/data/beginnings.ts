// What a thread begins with: the message it branched from, and who has answered
// before that. All of it is in the lines above it and is never shown twice.

import type { Message, Thread } from "@goober/protocol";
import { useEffect, useState } from "react";
import { listen } from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";

export interface Beginning {
  /** The one it branched from. Null when nothing had been said there. */
  message: Message | null;
  /** Agents who had answered in the line above, as far as it was read. */
  answered: readonly string[];
}

/** As much of a line is read, from the branch up. */
const READ = 60;
const PAUSE = 2_000;
const PURGED = ["message.purged", "session.purged"];

/**
 * Kept, so that a thread is as high as it was when somebody comes back to it.
 * With anything that is deleted all of it goes, and is read again when needed.
 */
const known = new Map<string, Beginning>();
listen((message) => {
  const isGone = message.push === "event" && PURGED.includes(message.kind);
  if (isGone || message.push === "resync_required") known.clear();
});

async function read(thread: Thread): Promise<Beginning> {
  const { session_id, parent_thread_id, fork_message_id, fork_place } = thread;
  if (fork_message_id === null || fork_place === null)
    return { message: null, answered: [] };
  const { messages } = await call("message.list", {
    session_id,
    ...(parent_thread_id === null ? {} : { thread_id: parent_thread_id }),
    before: fork_place + 1,
    limit: READ,
  });
  const answered = messages.flatMap(({ agent_id, body }) =>
    agent_id !== null && body !== null ? [agent_id] : [],
  );
  return {
    message: messages.find(({ id }) => id === fork_message_id) ?? null,
    answered: [...new Set(answered)],
  };
}

/**
 * Of each of these threads, in their order. Undefined for one that is not known
 * yet. When something in the session is deleted they are read again.
 */
export function useBeginnings(
  chain: readonly Thread[],
): (Beginning | undefined)[] {
  const [, setRound] = useState(0);
  const ids = chain.map(({ id }) => id).join();
  // biome-ignore lint/correctness/useExhaustiveDependencies: where a thread branched never changes.
  useEffect(() => {
    let wanted = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = async (which: readonly Thread[]) => {
      clearTimeout(timer);
      try {
        const found = await Promise.all(which.map(read));
        if (!wanted) return;
        for (const [at, { id }] of which.entries())
          known.set(id, found[at] as Beginning);
        setRound((round) => round + 1);
      } catch {
        if (wanted) timer = setTimeout(() => void load(which), PAUSE);
      }
    };
    void load(chain);
    const stop = listen((message) => {
      const isGone = message.push === "event" && PURGED.includes(message.kind);
      if (message.push === "subscribed" || isGone) void load(chain);
      // Not for another moment, also if the next answer takes a while.
      if (isGone) setRound((round) => round + 1);
    });
    return () => {
      wanted = false;
      clearTimeout(timer);
      stop();
    };
  }, [ids]);
  return chain.map(({ id }) => known.get(id));
}
