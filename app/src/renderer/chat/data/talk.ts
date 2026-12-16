// The page's one view of everything that is said: conversations that are open or
// were a moment ago, what was written and not sent yet, and what it costs. It
// follows the events along with the mirror, in nav/data/workspace.ts.

import type { Event, MessageDelta, UsageToday } from "@goober/protocol";
import { useEffect, useState, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { listen } from "../../nav/data/workspace.ts";
import { forgetMessages } from "../../settings/parts/messages.ts";
import { call, EngineError } from "../../shell/engine.ts";
import {
  Conversation,
  keyOf,
  type Line,
  type Shown,
  type Source,
  type View,
} from "./conversation.ts";
import { Outbox, type Unsent } from "./outbox.ts";

/** Conversations that stay up to date while nobody looks at them. */
const KEPT = 4;
/** The user's newest messages, to look for one that may have arrived. */
const RECENT = 50;

const codeOf = (error: unknown): string | undefined =>
  error instanceof EngineError ? error.code : undefined;

const GONE = ["session_not_found", "thread_not_found"];

const source: Source = {
  list: (params) => call("message.list", params),
  message: (id) => call("message.get", { id }),
  burst: (id) => call("burst.get", { id }),
  isGone: (error) => GONE.includes(codeOf(error) ?? ""),
};

const threadOf = ({ thread }: Line) =>
  thread === undefined ? {} : { thread_id: thread };

// What was not sent yet ----------------------------------------------------------

const page = crypto.randomUUID();
const lockOf = (page: string) => `goober.page/${page}`;
// Held for as long as this page is there, however it ends.
void navigator.locks.request(lockOf(page), () => new Promise(() => {}));

export const outbox = new Outbox(page, localStorage, {
  send: ({ session, thread }, text) =>
    call("session.send_message", {
      session_id: session,
      ...threadOf({ session, thread }),
      text,
    }),
  async recent({ session, thread }) {
    const { messages, waiting } = await call("message.list", {
      session_id: session,
      ...threadOf({ session, thread }),
      limit: RECENT,
    });
    return [...messages, ...waiting];
  },
  codeOf,
  async isThere(page) {
    const { held = [] } = await navigator.locks.query();
    return held.some(({ name }) => name === lockOf(page));
  },
  sent: (line, answer) => conversations.get(keyOf(line))?.put(answer),
});
window.addEventListener("storage", ({ key }) => outbox.changed(key));

// Following ----------------------------------------------------------------------

/** The one used last is the last. */
const conversations = new Map<string, Conversation>();
const users = new Map<string, number>();
/**
 * The subscription was taken on, so nothing is missed from now on. Only then is
 * the time to ask for what is there.
 */
let joined = false;

function receive(message: Delivery): void {
  switch (message.push) {
    case "subscribed":
      joined = true;
      for (const conversation of conversations.values()) refresh(conversation);
      money.changed();
      break;
    case "event":
      about(message);
      break;
    case "live":
      if (message.kind === "message.delta") {
        const piece = message.payload as MessageDelta;
        const { session_id: session, thread_id } = piece;
        const line = { session, thread: thread_id ?? undefined };
        conversations.get(keyOf(line))?.piece(piece);
      }
      break;
    case "resync_required":
      joined = false;
      for (const conversation of conversations.values()) conversation.reset();
      break;
  }
}

function about(event: Event): void {
  const { kind, entity_type, entity_id, data } = event;
  if (kind.startsWith("call.") || MONEY.has(kind)) money.changed();
  if (kind === "session.purged") outbox.forget(entity_id);
  // What was read out last can be what is gone now.
  if (kind === "session.purged" || kind === "message.purged") forgetMessages();
  if (entity_type === "session") {
    for (const each of conversations.values())
      if (each.line.session === entity_id) each.receive(event);
  } else if (typeof data.into_session_id === "string") {
    // What came out of a thread has no event of its own. This one, about the
    // thread, says where it went.
    tell(data.into_session_id, data.into_thread_id, event);
  } else tell(data.session_id, data.thread_id, event);
}

/** Pass it on to the line that it is about, if that is here. */
function tell(session: unknown, thread: unknown, event: Event): void {
  if (typeof session !== "string") return;
  const line = {
    session,
    thread: typeof thread === "string" ? thread : undefined,
  };
  conversations.get(keyOf(line))?.receive(event);
}

function refresh(conversation: Conversation): void {
  void conversation.load().then(() => outbox.look(conversation.line));
}

// This is loaded with the app, so the first of them has not come yet.
listen(receive);

/** Show a line of talk for as long as the screen is there. */
export function useConversation({ session, thread }: Line): Conversation {
  const key = keyOf({ session, thread });
  const [conversation] = useState(() => {
    const known = conversations.get(key);
    if (known) return known;
    const made = new Conversation({ session, thread }, source);
    conversations.set(key, made);
    if (joined) refresh(made);
    return made;
  });
  useEffect(() => {
    users.set(key, (users.get(key) ?? 0) + 1);
    conversations.delete(key);
    conversations.set(key, conversation);
    return () => {
      users.set(key, (users.get(key) ?? 1) - 1);
      tidy();
    };
  }, [key, conversation]);
  return conversation;
}

/** Let go of those that nobody has looked at for the longest time. */
function tidy(): void {
  const idle = [...conversations].filter(([key]) => !users.get(key));
  for (const [key, conversation] of idle.slice(0, -KEPT)) {
    conversation.close();
    conversations.delete(key);
    users.delete(key);
  }
}

export const useShown = (conversation: Conversation): Shown =>
  useSyncExternalStore(conversation.watch, conversation.shown);

/** One message. Nobody else is drawn again when it changes. */
export function useMessage(
  conversation: Conversation,
  id: string,
): View | undefined {
  const [watch] = useState(
    () => (changed: () => void) => conversation.watchMessage(id, changed),
  );
  return useSyncExternalStore(watch, () => conversation.message(id));
}

/** Whether the user has said nothing since. */
export const useIsRecent = (conversation: Conversation, id: string): boolean =>
  useSyncExternalStore(conversation.watch, () => conversation.isRecent(id));

export const useDraft = (line: Line): string =>
  useSyncExternalStore(outbox.watch, () => outbox.draft(line));

export const useUnsent = (line: Line): readonly Unsent[] =>
  useSyncExternalStore(outbox.watch, () => outbox.unsent(line));

// What it costs -------------------------------------------------------------------

/** Events after which an amount can be another one. */
const MONEY = new Set([
  "message.completed",
  "message.interrupted",
  "price.set",
  "spend.day_started",
  "spend.day_corrected",
]);
/** Several events come at once. */
const TOGETHER = 150;

/** Says that amounts have changed. They have to be asked for then. */
class Money {
  #round = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;
  readonly #listeners = new Set<() => void>();

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };
  readonly round = (): number => this.#round;

  changed(): void {
    this.#timer ??= setTimeout(() => {
      this.#timer = undefined;
      this.#round++;
      for (const listener of [...this.#listeners]) listener();
    }, TOGETHER);
  }
}

const money = new Money();

/**
 * An amount that is asked for again whenever something was spent. The last one
 * stays until there is a new one, and while there is no connection.
 */
export function useAmount<T>(ask: () => Promise<T>): T | undefined {
  const round = useSyncExternalStore(money.watch, money.round);
  const [known, setKnown] = useState<{ ask: () => Promise<T>; value: T }>();
  // biome-ignore lint/correctness/useExhaustiveDependencies: another round asks again.
  useEffect(() => {
    let wanted = true;
    ask().then(
      (value) => {
        if (wanted) setKnown({ ask, value });
      },
      () => {},
    );
    return () => {
      wanted = false;
    };
  }, [ask, round]);
  return known?.ask === ask ? known.value : undefined;
}

/** Midnight comes without an event, and the first one is only the next call. */
function watchTheDay(): void {
  const now = new Date();
  const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  setTimeout(
    () => {
      money.changed();
      watchTheDay();
    },
    next.getTime() - now.getTime() + 1_000,
  );
}
watchTheDay();
// The Mac may have slept through it.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") money.changed();
});

const askToday = (): Promise<UsageToday> => call("usage.today", {});
export const useToday = (): UsageToday | undefined => useAmount(askToday);
