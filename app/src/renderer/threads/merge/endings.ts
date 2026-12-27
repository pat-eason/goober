// Which threads are about to end, for as long as the app runs.

import type { Thread } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { listen } from "../../nav/data/workspace.ts";
import { call, EngineError } from "../../shell/engine.ts";
import { Ending, type Kept, type State } from "./ending.ts";

/**
 * In the same place as the drafts of the chat: see chat/data/outbox.ts. The app
 * keeps it in its memory and in no file.
 */
const PREFIX = "goober.ending/";
const keyOf = ({ session_id, id }: Thread) => `${PREFIX}${session_id}/${id}`;

const endings = new Map<string, { session: string; ending: Ending }>();
/** The threads whose form is open, also while something else is looked at. */
let open: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

function setOpen(id: string, isOpen: boolean): void {
  const now = new Set(open);
  if (isOpen) now.add(id);
  else now.delete(id);
  open = now;
  for (const listener of [...listeners]) listener();
}

function read(key: string): Kept | undefined {
  const text = localStorage.getItem(key);
  return text === null ? undefined : (JSON.parse(text) as Kept);
}

function endingOf(thread: Thread): Ending {
  const { id, session_id: session } = thread;
  const known = endings.get(id);
  if (known) return known.ending;
  const key = keyOf(thread);
  const ending = new Ending(
    id,
    {
      preview: () => call("thread.merge.preview", { id }),
      draft: (kind, shown_micro_usd, shown_on_plan) => {
        const shown = { shown_micro_usd, shown_on_plan };
        return call("thread.merge.draft", { id, kind, ...shown });
      },
      confirm: (seq, how) => call("thread.merge.confirm", { id, seq, how }),
      codeOf: (error) =>
        error instanceof EngineError ? error.code : undefined,
    },
    read(key),
    (kept) => {
      // It can be over by the time that an answer comes.
      if (endings.has(id)) localStorage.setItem(key, JSON.stringify(kept));
    },
  );
  endings.set(id, { session, ending });
  return ending;
}

/** It has ended, or its text is to be gone. */
function forget(id: string, session: string): void {
  endings.delete(id);
  localStorage.removeItem(`${PREFIX}${session}/${id}`);
  setOpen(id, false);
}

listen((message) => {
  if (message.push !== "event") return;
  const { kind, entity_type, entity_id, data } = message;
  for (const { session, ending } of endings.values())
    if (session === data.session_id) ending.receive(message);
  if (
    entity_type === "thread" &&
    /^thread\.(merged|handed_off|discarded)$/.test(kind)
  )
    forget(entity_id, String(data.session_id));
  if (kind !== "session.purged") return;
  // Also those of which this page has not read anything yet.
  const gone = Object.keys(localStorage).filter((key) =>
    key.startsWith(`${PREFIX}${entity_id}/`),
  );
  for (const key of gone)
    forget(key.slice(PREFIX.length + entity_id.length + 1), entity_id);
});

export function useEnding(thread: Thread): { ending: Ending; state: State } {
  // biome-ignore lint/correctness/useExhaustiveDependencies: nothing else of it counts.
  const ending = useMemo(() => endingOf(thread), [thread.id]);
  return { ending, state: useSyncExternalStore(ending.watch, ending.state) };
}

/** Whether the form is open for this thread, and how to open or close it. */
export function useOpen(id: string): [boolean, (isOpen: boolean) => void] {
  const isOpen = useSyncExternalStore(
    (changed) => {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    () => open.has(id),
  );
  return [isOpen, (isOpen) => setOpen(id, isOpen)];
}
