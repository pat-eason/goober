// The page's one view of everything that is said: conversations that are open or
// were a moment ago, what was written and not sent yet, and what it costs. It
// follows the events along with the mirror, in nav/data/workspace.ts.

import type {
  BurstPlace,
  Event,
  Message,
  MessageDelta,
  UsageToday,
  Versioned,
} from "@goober/protocol";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import type { Delivery } from "../../../preload/api.ts";
import { unsent } from "../../nav/data/unsent.ts";
import { isFollowing, listen } from "../../nav/data/workspace.ts";
import { forgetMessages } from "../../settings/parts/messages.ts";
import { call, EngineError } from "../../shell/engine.ts";
import {
  Conversation,
  keyOf,
  type Line,
  lineOf,
  type Position,
  type Shown,
  type Source,
  type View,
} from "./conversation.ts";
import { Outbox, type Unsent } from "./outbox.ts";

/** Conversations that stay up to date while nobody looks at them. */
const KEPT = 12;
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

export const page = crypto.randomUUID();
const lockOf = (page: string) => `goober.page/${page}`;
// Held for as long as this page is there, however it ends.
void navigator.locks.request(lockOf(page), () => new Promise(() => {}));

/** Whether a page that has begun something can still end it. */
export async function isPageThere(page: string): Promise<boolean> {
  const { held = [] } = await navigator.locks.query();
  return held.some(({ name }) => name === lockOf(page));
}

export const outbox = new Outbox(page, unsent, {
  send: ({ session, thread }, text, client, skill) =>
    call("session.send_message", {
      session_id: session,
      ...threadOf({ session, thread }),
      text,
      client_id: client,
      ...(skill && { skill }),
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
  isThere: isPageThere,
  sent: (line, answer) => put(line, answer),
});
window.addEventListener("storage", ({ key }) => outbox.changed(key));

// Following ----------------------------------------------------------------------

/** The one used last is the last. */
const conversations = new Map<string, Conversation>();
const users = new Map<string, number>();
/** Where the reader was in those that were let go. It is in no file. */
const positions = new Map<string, Position>();

function receive(message: Delivery): void {
  switch (message.push) {
    case "subscribed":
      for (const conversation of conversations.values()) refresh(conversation);
      money.changed();
      break;
    case "event":
      about(message);
      break;
    case "live":
      if (message.kind === "message.delta") {
        const piece = message.payload as MessageDelta;
        at(piece)?.piece(piece);
      } else if (message.kind === "burst.place") {
        const place = message.payload as BurstPlace;
        at(place)?.refreshBurst(place.burst_id);
      }
      break;
    case "resync_required":
      for (const conversation of conversations.values()) conversation.reset();
      break;
  }
}

/** The conversation that a live message is about, if somebody has it open. */
const at = ({ session_id: session, thread_id }: MessageDelta | BurstPlace) =>
  conversations.get(keyOf({ session, thread: thread_id ?? undefined }));

function about(event: Event): void {
  const { kind, entity_type, entity_id, data } = event;
  if (kind.startsWith("call.") || MONEY.has(kind)) money.changed();
  if (kind === "session.purged") {
    outbox.forget(entity_id);
    for (const key of positions.keys())
      if (key.split("/")[0] === entity_id) positions.delete(key);
  }
  // What was read out last can be what is gone now.
  if (kind === "session.purged" || kind === "message.purged") forgetMessages();
  if (entity_type === "session") {
    for (const each of conversations.values())
      if (each.line.session === entity_id) each.receive(event);
  } else {
    const line = lineOf(data);
    if (line) conversations.get(keyOf(line))?.receive(event);
  }
}

/** A message that came with an answer, before the event about it. */
export function put(line: Line, answer: Versioned<Message>): void {
  conversations.get(keyOf(line))?.put(answer);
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
    const made = new Conversation(
      { session, thread },
      source,
      positions.get(key),
    );
    positions.delete(key);
    conversations.set(key, made);
    if (isFollowing()) refresh(made);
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
    if (conversation.position) positions.set(key, conversation.position);
    conversation.close();
    conversations.delete(key);
    users.delete(key);
  }
}

/** A message that a line has to show, wherever the reader is in it. */
export interface Wanted {
  id: string;
  place: number;
}

const wanted = new Map<string, Wanted>();
const wanting = new Set<() => void>();

/**
 * Go to a message of a line, with the keyboard, and load what is before it if
 * need be. It happens as soon as the line is on the screen.
 */
export function showMessage(line: Line, message: Wanted): void {
  wanted.set(keyOf(line), message);
  for (const each of [...wanting]) each();
}

/** Calls `show` once for each message that this line has to show. */
export function useWanted(line: Line, show: (message: Wanted) => void): void {
  const latest = useRef(show);
  latest.current = show;
  const key = keyOf(line);
  useEffect(() => {
    const look = () => {
      const message = wanted.get(key);
      if (!message) return;
      wanted.delete(key);
      latest.current(message);
    };
    look();
    wanting.add(look);
    return () => {
      wanting.delete(look);
    };
  }, [key]);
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

/**
 * When the message before this one was written. Undefined when it is the first of
 * all, and null while there is one that isn't here yet.
 */
export const useDayBefore = (
  conversation: Conversation,
  id: string,
): number | null | undefined =>
  useSyncExternalStore(conversation.watch, () => {
    const before = conversation.before(id);
    return before ? before.created_at : before;
  });

/** Which message is right above this one. */
export const useIdBefore = (
  conversation: Conversation,
  id: string,
): string | undefined =>
  useSyncExternalStore(conversation.watch, () => conversation.before(id)?.id);

/** Whether there is a word of it, which for a reply can be long after it began. */
export function useHasWords(conversation: Conversation, id: string): boolean {
  const watch = useCallback(
    (changed: () => void) => conversation.watchMessage(id, changed),
    [conversation, id],
  );
  return useSyncExternalStore(
    watch,
    () => (conversation.message(id)?.text ?? "").trim() !== "",
  );
}

/** Whether a reply of this agent waits for another one on the same plan. */
export const useWaits = (
  conversation: Conversation,
  agent: string | null,
): boolean =>
  useSyncExternalStore(
    conversation.watch,
    () =>
      agent !== null && conversation.shown().burst?.waits_for_place === agent,
  );

/** Whether this reply only goes on once the user has answered a question. */
export const useAsks = (conversation: Conversation, id: string): boolean =>
  useSyncExternalStore(
    conversation.watch,
    () => conversation.shown().burst?.question?.reply?.message_id === id,
  );

/** Whether the user has said nothing since. */
export const useIsRecent = (conversation: Conversation, id: string): boolean =>
  useSyncExternalStore(conversation.watch, () => conversation.isRecent(id));

/** Whether nothing comes after it, and nobody is about to write something. */
export const useIsLast = (conversation: Conversation, id: string): boolean =>
  useSyncExternalStore(conversation.watch, () => conversation.isLast(id));

export const useDraft = (line: Line): string =>
  useSyncExternalStore(outbox.watch, () => outbox.draft(line));

/** Whether the user has written something there, and not only the app. */
export const useHasWritten = (line: Line): boolean =>
  useSyncExternalStore(outbox.watch, () => outbox.hasWritten(line));

/** The same for a whole session with its threads. What was refused counts too. */
export const useIsWritten = (session: string): boolean =>
  useSyncExternalStore(outbox.watch, () => outbox.written().has(session));

/** What the app has put there for the user to go on from. */
export const useBegun = (line: Line): string =>
  useSyncExternalStore(outbox.watch, () => outbox.begun(line));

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
