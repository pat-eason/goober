// A thread, with the map of all threads of its session above it. One tab shows
// one thread, and can go from one to another. Closing it ends nothing: the
// thread is on the map, and at the message where it began.

import type { TabKind } from "@goober/protocol";
import { outbox } from "../../chat/data/talk.ts";
import { beginning } from "../../identifiers/names.tsx";
import { useOne } from "../../nav/data/workspace.ts";
import { Confirm } from "../../settings/parts/confirm.tsx";
import { findThread, watchThreads } from "../../threads/data/threads.ts";
import { OneThread } from "../../threads/session.tsx";
import {
  type ClosingProps,
  fullName,
  type PanelProps,
  registerKind,
  type TabFacts,
} from "./kinds.ts";
import { ownName } from "./names.ts";

const KIND: TabKind = "thread";

/** Written here and not sent. */
const hasDraft = (session: string, thread: string): boolean =>
  outbox.draft({ session, thread }).trim() !== "";

/** What was said last about each, with its session. */
const drafts = new Map<string, { session: string; has: boolean }>();
/** Not with every letter, because all tabs are drawn again then. */
const watchDrafts = (changed: () => void): (() => void) =>
  outbox.watch(() => {
    const isNew = [...drafts].some(
      ([id, { session, has }]) => hasDraft(session, id) !== has,
    );
    if (isNew) changed();
  });

function facts(id: string | null): TabFacts {
  const found = findThread(id ?? "");
  if (found === undefined) return { name: "Thread", closes: "at_once" };
  const { thread, threads, doing } = found;
  const own = ownName(thread.title) ?? (beginning(thread) || undefined);
  // Before anything was said in it, the number is what tells it from others, so
  // that is never cut.
  const tail = ` ${[...threads.keys()].indexOf(thread.id) + 1}`;
  const { session_id: session } = thread;
  const has = hasDraft(session, thread.id);
  drafts.set(thread.id, { session, has });
  return {
    ...(own === undefined ? { name: "Thread", tail } : { name: own }),
    works: doing === "writing",
    closes: has ? "asks" : "at_once",
  };
}

function Panel({ id, place, turned }: PanelProps) {
  const here = place !== "home" && "session" in place ? place.session : "";
  const session = useOne("sessions", here);
  const project = useOne("projects", session?.project_id ?? "");
  if (id === null || !session || !project) return null;
  return (
    <OneThread
      session={session}
      project={project}
      thread={id}
      turned={turned}
    />
  );
}

const Closing = ({ facts, remove, done }: ClosingProps) => (
  <Confirm
    title={`Close "\u2068${fullName(facts)}\u2069"?`}
    action="Close the tab"
    run={remove}
    close={done}
  >
    <p>
      You have written something here that isn't sent. It stays in the field
      until you quit Goober, and the thread stays on the map.
    </p>
  </Confirm>
);

registerKind({
  kind: KIND,
  facts,
  watch(changed) {
    const stops = [watchThreads(changed), watchDrafts(changed)];
    return () => {
      for (const stop of stops) stop();
    };
  },
  Panel,
  // What was written and how far it was read are kept without it.
  keep: false,
  Closing,
});
