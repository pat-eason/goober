// The threads of the session that is open, what goes on in each of them, and
// what the user can do with them. Each session has a mirror of its own, as in
// nav/data/mirror.ts, that hears the events of the one subscription.

import type { Event, Thread } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Kind } from "../../nav/data/mirror.ts";
import {
  isFollowing,
  listen,
  pages,
  unlessGone,
} from "../../nav/data/workspace.ts";
import { call } from "../../shell/engine.ts";
import { Feed } from "./feed.ts";
import { isOver } from "./tree.ts";

/** The key of the main line among what goes on in each line. */
export const MAIN = "main";

/** What somebody who looks elsewhere wants to know about a line. */
export type Doing = "quiet" | "writing" | "asking";

/** Lines that are asked about at once. */
const AT_ONCE = 8;

/**
 * A thread without a title is called by how the user began it. So what it is
 * called changes with its first message, and when a message is purged.
 */
function renamedBy(
  { kind, data: { thread_id: id } }: Event,
  known: { threads: ReadonlyMap<string, Thread> } | undefined,
): string | undefined {
  const isNew = kind === "message.queued";
  if (!isNew && kind !== "message.purged") return undefined;
  if (typeof id !== "string") return undefined;
  // One that isn't known yet is on its way, and may have been read before.
  const thread = known?.threads.get(id);
  return thread?.title || (isNew && thread?.first_words) ? undefined : id;
}

const kindsOf = (session: string) => {
  const isHere = ({ data }: Event) => data.session_id === session;

  const threads: Kind<Thread> = {
    all: () =>
      pages((page) => call("thread.list", { session_id: session, ...page })),
    one: (id) => unlessGone("thread_not_found", call("thread.get", { id })),
    about(event) {
      if (!isHere(event)) return undefined;
      if (event.entity_type === "thread") return event.entity_id;
      return renamedBy(event, feeds.get(session)?.mirror.state().things);
    },
  };

  const doing: Kind<Doing> = {
    async all() {
      const open = await pages((page) =>
        call("thread.list_open", { session_id: session, ...page }),
      );
      const lines = [MAIN, ...open.items.map(([id]) => id)];
      const items: [string, Doing][] = [];
      let { seq } = open;
      while (lines.length > 0) {
        const some = lines.splice(0, AT_ONCE);
        const found = await Promise.all(some.map((id) => doing.one(id)));
        for (const [at, answer] of found.entries()) {
          seq = Math.min(seq, answer.seq);
          if (answer.value) items.push([some[at] ?? MAIN, answer.value]);
        }
      }
      return { seq, items };
    },
    async one(id) {
      const { seq, burst } = await call("message.list", {
        session_id: session,
        ...(id === MAIN ? {} : { thread_id: id }),
        limit: 1,
      });
      if (burst === null) return { seq, value: "quiet" };
      return { seq, value: burst.state === "waiting" ? "asking" : "writing" };
    },
    about(event) {
      if (event.entity_type !== "burst" || !isHere(event)) return undefined;
      const { thread_id } = event.data;
      return typeof thread_id === "string" ? thread_id : MAIN;
    },
  };
  return { threads, doing };
};

/** Sessions whose threads stay known while nobody looks. The last was used last. */
const KEPT = 4;
type Threads = Feed<ReturnType<typeof kindsOf>>;
const feeds = new Map<string, Threads>();

listen((message) => {
  for (const feed of feeds.values()) feed.receive(message);
  if (message.push !== "event" || message.kind !== "session.purged") return;
  // All titles are gone with it, and no event names the threads.
  const mirror = feeds.get(message.entity_id)?.mirror;
  for (const id of mirror?.state().things.threads.keys() ?? [])
    mirror?.refresh("threads", id);
});

/** Those who want to know of all sessions. */
const watchers = new Set<() => void>();
const tellAll = (): void => {
  for (const watcher of [...watchers]) watcher();
};

function feedOf(session: string): Threads {
  let feed = feeds.get(session);
  if (feed === undefined) {
    feed = new Feed(kindsOf(session), isFollowing());
    feed.mirror.watch(tellAll);
  }
  feeds.delete(session);
  feeds.set(session, feed);
  for (const id of [...feeds.keys()].slice(0, -KEPT)) feeds.delete(id);
  return feed;
}

/** Hear of whatever changes in a session that somebody looks at. */
export function watchThreads(changed: () => void): () => void {
  watchers.add(changed);
  return () => watchers.delete(changed);
}

/** All of a session, once they are known. */
export function knownThreads(
  session: string,
): Promise<ReadonlyMap<string, Thread>> {
  const { mirror } = feedOf(session);
  return new Promise((done) => {
    const look = () => {
      const { phase, things } = mirror.state();
      if (phase !== "ready") return;
      stop();
      done(things.threads);
    };
    const stop = mirror.watch(look);
    look();
  });
}

/** What goes on in the lines of a session, as far as it is known. */
export const doingIn = (session: string): ReadonlyMap<string, Doing> =>
  feeds.get(session)?.mirror.state().things.doing ?? new Map();

/** A thread of a session that somebody looks at, with the others in it. */
export function findThread(
  id: string,
):
  | { thread: Thread; threads: ReadonlyMap<string, Thread>; doing: Doing }
  | undefined {
  for (const { mirror } of feeds.values()) {
    const { threads, doing } = mirror.state().things;
    const thread = threads.get(id);
    if (thread) return { thread, threads, doing: doing.get(id) ?? "quiet" };
  }
  return undefined;
}

/** Undefined until they are known. */
export function useThreads(session: string):
  | {
      threads: ReadonlyMap<string, Thread>;
      doing: ReadonlyMap<string, Doing>;
    }
  | undefined {
  const { mirror } = useMemo(() => feedOf(session), [session]);
  const { phase, things } = useSyncExternalStore(mirror.watch, mirror.state);
  return phase === "ready" ? things : undefined;
}

// Changing ----------------------------------------------------------------------

/** Begin a thread after a message, where it was written. */
export async function branch(message: {
  id: string;
  session_id: string;
  thread_id: string | null;
}): Promise<Thread> {
  const { id, session_id, thread_id } = message;
  const answer = await call("thread.fork", {
    session_id,
    at_message_id: id,
    ...(thread_id === null ? {} : { parent_thread_id: thread_id }),
  });
  put(answer);
  return answer.value;
}

/** Take in an answer about a thread that did not come from the mirror. */
export function put(answer: { seq: number; value: Thread }): void {
  const { id, session_id } = answer.value;
  feedOf(session_id).mirror.put("threads", id, answer);
}

const change = (
  { id, session_id }: Thread,
  patch: Partial<Thread>,
  run: () => Promise<{ seq: number; value: Thread }>,
): Promise<void> =>
  feedOf(session_id).mirror.change(
    "threads",
    id,
    // It can have ended while this was on its way, and that is what counts.
    (now) => (isOver(now.status) && patch.status ? now : { ...now, ...patch }),
    run,
  );

export const setParked = (thread: Thread, parked: boolean): Promise<void> =>
  change(thread, { status: parked ? "parked" : "open" }, () =>
    call(parked ? "thread.park" : "thread.reopen", { id: thread.id }),
  );

export const rename = (thread: Thread, title: string): Promise<void> =>
  change(thread, { title: title === "" ? null : { text: title } }, () =>
    call("thread.rename", { id: thread.id, title }),
  );
