// The page's one view of everything that is said: conversations that are open or
// were a moment ago, what was written and not sent yet, and what it costs. There
// is one subscription for all of them, and it begins with the first one.

import type { Event, MessageDelta, UsageToday } from "@goober/protocol";
import { useEffect, useState, useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { call, EngineError, follow } from "../../shell/engine.ts";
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
/** Until a subscription that did not work is tried again, in milliseconds. */
const AGAIN = 1_000;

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
let unfollow: (() => void) | undefined;
let starting = false;
/** The subscription was taken on, so nothing is missed from now on. */
let joined = false;
let connected = false;

/** Subscribe first, and ask for what is there once that was taken on. */
async function start(): Promise<void> {
  if (starting || unfollow !== undefined || conversations.size === 0) return;
  starting = true;
  try {
    // An answer that says how far the log is. Nothing before it is needed.
    const { seq } = await call("settings.get", { keys: [] });
    unfollow = follow(seq, receive);
  } catch {
    // A connection that comes back starts it too, and twice does no harm.
    setTimeout(() => connected && void start(), AGAIN);
  } finally {
    starting = false;
  }
}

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
      unfollow = undefined;
      joined = false;
      for (const conversation of conversations.values()) conversation.reset();
      void start();
      break;
  }
}

function about(event: Event): void {
  const { kind, entity_type, entity_id, data } = event;
  if (kind.startsWith("call.") || MONEY.has(kind)) money.changed();
  if (kind === "session.purged") outbox.forget(entity_id);
  const session = entity_type === "session" ? entity_id : data.session_id;
  if (entity_type === "session") {
    for (const each of conversations.values())
      if (each.line.session === session) each.receive(event);
  } else if (typeof session === "string") {
    const { thread_id } = data;
    const thread = typeof thread_id === "string" ? thread_id : undefined;
    conversations.get(keyOf({ session, thread }))?.receive(event);
  }
}

function refresh(conversation: Conversation): void {
  void conversation.load().then(() => outbox.look(conversation.line));
}

window.goober.onStatus(({ state }) => {
  connected = state === "connected";
  if (connected) void start();
});

/** Show a line of talk for as long as the screen is there. */
export function useConversation({ session, thread }: Line): Conversation {
  const key = keyOf({ session, thread });
  const [conversation] = useState(() => {
    const known = conversations.get(key);
    if (known) return known;
    const made = new Conversation({ session, thread }, source);
    conversations.set(key, made);
    if (joined) refresh(made);
    else if (connected) void start();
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
