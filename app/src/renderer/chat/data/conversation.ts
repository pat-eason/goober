// One line of talk: the main line of a session, or a thread in it. It keeps what
// was said there as the engine has it, and follows what is added.
//
// - Loading gives the end of the line. What is before it is asked for when the
//   user goes there.
// - An event says which message or burst changed, and that one is asked for. An
//   answer says how new it is, so an old one never replaces a newer one.
// - Pieces of a reply are added to the text that is there. If one is missing the
//   message is asked for again.
// - After a lost connection the end is loaded again, because pieces of that time
//   are gone. What is known stays, if the two parts still meet.
//
// Whoever shows it can watch the line, which changes when there is another
// message, or one message, which also changes while it is being written. So a
// piece of a reply makes nothing else draw itself again.

import {
  type Burst,
  CHAT_LIMITS,
  type Event,
  type ListMessages,
  type Message,
  type MessageDelta,
  type MessagePage,
  type StoredText,
  type Versioned,
} from "@goober/protocol";
import { type Block, Markdown } from "../text/markdown.ts";

/** Which line of talk. Without a thread it is the main one. */
export interface Line {
  session: string;
  thread?: string | undefined;
}

export const keyOf = ({ session, thread }: Line): string =>
  thread === undefined ? session : `${session}/${thread}`;

/**
 * The line that the `data` of an event is about. What came out of a thread has
 * no event of its own: the one about the thread says where it went.
 */
export function lineOf(data: Event["data"]): Line | undefined {
  const [session, thread] =
    "into_session_id" in data
      ? [data.into_session_id, data.into_thread_id]
      : [data.session_id, data.thread_id];
  if (typeof session !== "string") return undefined;
  return { session, thread: typeof thread === "string" ? thread : undefined };
}

/** What a conversation asks of the engine. */
export interface Source {
  list(params: ListMessages): Promise<MessagePage>;
  message(id: string): Promise<Versioned<Message>>;
  burst(id: string): Promise<Versioned<Burst>>;
  /** Whether an error says that there is no such thing any more. */
  isGone(error: unknown): boolean;
}

/** A message as it is now. Another object when anything about it has changed. */
export interface View {
  readonly message: Message;
  /**
   * What it says, up to the last piece that has come. Undefined when it has no
   * text or the text was deleted.
   */
  readonly text: string | undefined;
  /** The same, to be drawn. */
  readonly blocks: readonly Block[] | undefined;
}

/**
 * Some messages in a row. They are drawn and taken out together, so a chunk
 * keeps its messages: more come only at the end of the last one.
 */
export interface Chunk {
  readonly key: number;
  readonly ids: readonly string[];
}

/** How many messages come after it. A reply counts once, when it begins. */
export function newSince(
  id: string | undefined,
  chunks: readonly Pick<Chunk, "ids">[],
): number {
  const ids = chunks.flatMap(({ ids }) => ids);
  const at = id === undefined ? -1 : ids.indexOf(id);
  return at < 0 ? 0 : ids.length - 1 - at;
}

export interface Shown {
  /**
   * - `loading`: nothing to show yet.
   * - `trying`: nothing to show yet, and it has failed at least once.
   * - `ready`: the end of the line is there, and kept up to date.
   * - `gone`: there is no such line.
   */
  readonly phase: "loading" | "trying" | "ready" | "gone";
  readonly chunks: readonly Chunk[];
  /** Waiting for their turn, the oldest first. */
  readonly waiting: readonly Message[];
  /** The one that is going on. */
  readonly burst: Burst | undefined;
  /** There is something before the first message here. */
  readonly more: boolean;
  /** What is before it is on its way, or could not be had. */
  readonly earlier: "idle" | "asking" | "failed";
}

/** Where the reader is, to come back to. At the end it is undefined. */
export interface Position {
  id: string;
  /** Of that message in the line. */
  place: number;
  /** How far the message begins below the upper edge, in pixels. */
  offset: number;
}

export const CHUNK = 20;
const FIRST_PAGE = 60;
const NEXT_PAGE = 60;
/** Pieces that come within this time are drawn together, in milliseconds. */
const TOGETHER = 40;
const FIRST_PAUSE = 250;
const LONGEST_PAUSE = 5_000;
/** Before every event. They start at 1. */
const LONG_AGO = -1;

const textIn = (body: StoredText | null): string | undefined =>
  body !== null && body !== "purged" ? body.text : undefined;

interface Entry {
  seq: number;
  message: Message;
  /** With the pieces that came since the message was asked for. */
  text: string | undefined;
  /** Made when somebody wants to see it. */
  markdown: Markdown | undefined;
  view: View;
}

export class Conversation {
  readonly line: Line;
  /** Kept for the screen while it is away. */
  position: Position | undefined;
  /** The last message that was there when the user went up from the end. */
  leftAt: string | undefined;
  /** How high each chunk was when it was last drawn. */
  readonly heights = new Map<number, number>();
  readonly #source: Source;
  readonly #entries = new Map<string, Entry>();
  /**
   * Without a message it was waiting and is not any more. That is kept, or an
   * older answer that comes late would bring it back.
   */
  readonly #waiting = new Map<string, { seq: number; message?: Message }>();
  /** Pieces of replies that are not here yet. */
  readonly #early = new Map<string, MessageDelta[]>();
  /** Being asked for. True when it has to be asked for once more. */
  readonly #asking = new Map<string, boolean>();
  readonly #undrawn = new Set<string>();
  readonly #listeners = new Set<() => void>();
  readonly #watchers = new Map<string, Set<() => void>>();
  /** Without one nothing is going on, and since when that is known. */
  #before:
    | { of: Shown; all: Map<string, Message | null | undefined> }
    | undefined;
  #burst: { seq: number; burst: Burst | undefined } = {
    seq: LONG_AGO,
    burst: undefined,
  };
  #chunks: readonly Chunk[] = [];
  #nextKey = 0;
  #earlier: number | null = null;
  /** The last event that the end of the line knew of when it was loaded. */
  #seq = LONG_AGO;
  #loading = false;
  #loadAgain = false;
  /** Nothing of what is here may stay when the end is loaded the next time. */
  #outdated = false;
  #closed = false;
  #failures = 0;
  #pause: ReturnType<typeof setTimeout> | undefined;
  #drawing: ReturnType<typeof setTimeout> | undefined;
  #shown: Shown = {
    phase: "loading",
    chunks: [],
    waiting: [],
    burst: undefined,
    more: false,
    earlier: "idle",
  };

  constructor(line: Line, source: Source, position?: Position) {
    this.line = line;
    this.#source = source;
    this.position = position;
  }

  // Both are handed to React as they are.
  readonly shown = (): Shown => this.#shown;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  message(id: string): View | undefined {
    return this.#entries.get(id)?.view;
  }

  watchMessage(id: string, changed: () => void): () => void {
    const watchers = this.#watchers.get(id) ?? new Set();
    this.#watchers.set(id, watchers.add(changed));
    return () => {
      watchers.delete(changed);
      if (watchers.size === 0 && this.#watchers.get(id) === watchers)
        this.#watchers.delete(id);
    };
  }

  /** All that is here, the oldest first. */
  *messages(): Generator<Message> {
    for (const { ids } of this.#chunks)
      for (const id of ids) {
        const entry = this.#entries.get(id);
        if (entry) yield entry.message;
      }
  }

  /** The newest first. */
  *#backwards(): Generator<Message> {
    for (const { ids } of this.#chunks.toReversed())
      for (const id of ids.toReversed()) {
        const entry = this.#entries.get(id);
        if (entry) yield entry.message;
      }
  }

  /**
   * The one before it. Undefined when it is the first of all, and null while what
   * comes before it isn't here.
   */
  before(id: string): Message | null | undefined {
    if (this.#before?.of !== this.#shown) {
      // For all of them at once, because each one in the page asks.
      const all = new Map<string, Message | null | undefined>();
      let before: Message | null | undefined = this.#shown.more
        ? null
        : undefined;
      for (const message of this.messages()) {
        all.set(message.id, before);
        before = message;
      }
      this.#before = { of: this.#shown, all };
    }
    return this.#before.all.get(id);
  }

  /** Whether this message belongs to the last thing that the user has asked. */
  isRecent(id: string): boolean {
    if (this.#shown.waiting.length > 0) return false;
    for (const message of this.#backwards()) {
      if (message.id === id) return true;
      if (message.author === "user") return false;
    }
    return false;
  }

  /** Whether nothing comes after it, and nobody is about to write something. */
  isLast(id: string): boolean {
    const { waiting, burst } = this.#shown;
    if (waiting.length > 0 || burst !== undefined) return false;
    return this.#backwards().next().value?.id === id;
  }

  /** The replies of the burst that is going on, the oldest first. */
  replies(): Message[] {
    const burst = this.#burst.burst?.id;
    if (burst === undefined) return [];
    const found: Message[] = [];
    for (const message of this.#backwards()) {
      if (message.burst_id !== burst) break;
      if (message.author === "agent") found.unshift(message);
    }
    return found;
  }

  // Loading ---------------------------------------------------------------------

  /** The end of the line. Only after a subscription was taken on. */
  async load(): Promise<void> {
    if (this.#loading) {
      this.#loadAgain = true;
      return;
    }
    clearTimeout(this.#pause);
    this.#loading = true;
    try {
      do {
        this.#loadAgain = false;
        this.#take(await this.#end());
        this.#failures = 0;
      } while (this.#loadAgain);
    } catch (error) {
      if (this.#source.isGone(error)) {
        this.#show({ phase: "gone" });
      } else if (!this.#closed) {
        if (this.#shown.phase === "loading") this.#show({ phase: "trying" });
        const pause = Math.min(
          FIRST_PAUSE * 2 ** this.#failures++,
          LONGEST_PAUSE,
        );
        this.#pause = setTimeout(() => void this.load(), pause);
      }
    } finally {
      this.#loading = false;
    }
  }

  /**
   * With what the reader was at, the first time. It is shown at once then, and
   * not after the end was.
   */
  async #end(): Promise<MessagePage> {
    let page = await this.#source.list(this.#ask(FIRST_PAGE));
    const wanted = this.#chunks.length === 0 ? this.position?.place : undefined;
    while (
      wanted !== undefined &&
      page.earlier !== null &&
      (page.messages[0]?.place ?? 0) > wanted
    ) {
      const before = await this.#source.list(
        this.#ask(CHAT_LIMITS.page, page.earlier),
      );
      const messages = [...before.messages, ...page.messages];
      page = { ...page, messages, earlier: before.earlier };
    }
    return page;
  }

  /**
   * The numbers of events have gone back, as they do after a power cut. So what
   * is known is older than whatever comes now.
   */
  reset(): void {
    this.#seq = LONG_AGO;
    this.#outdated = true;
    for (const entry of this.#entries.values()) entry.seq = LONG_AGO;
    for (const entry of this.#waiting.values()) entry.seq = LONG_AGO;
    this.#burst.seq = LONG_AGO;
  }

  /** Nobody looks any more. */
  close(): void {
    this.#closed = true;
    clearTimeout(this.#pause);
    clearTimeout(this.#drawing);
  }

  #ask(limit: number, before?: number): ListMessages {
    const { session, thread } = this.line;
    return {
      session_id: session,
      ...(thread === undefined ? {} : { thread_id: thread }),
      ...(before === undefined ? {} : { before }),
      limit,
    };
  }

  #take(page: MessagePage): void {
    const { seq, messages, waiting, burst, earlier } = page;
    const last = this.#placeOf(this.#chunks.at(-1)?.ids.at(-1));
    const first = messages[0]?.place ?? null;
    // If there are messages between the two parts, the old one goes.
    const gap =
      last === undefined || (first !== null && first > last && earlier);
    if (gap || this.#outdated) {
      this.#outdated = false;
      this.#chunks = [];
      this.heights.clear();
      this.#entries.clear();
      this.#earlier = earlier;
    }
    this.#seq = seq;
    for (const message of messages) this.#put(message, seq);
    const here = new Set(waiting.map(({ id }) => id));
    for (const [id, known] of this.#waiting)
      if (known.seq <= seq && !here.has(id)) this.#waiting.set(id, { seq });
    for (const message of waiting) this.#put(message, seq);
    if (this.#burst.seq <= seq)
      this.#burst = { seq, burst: burst ?? undefined };
    this.#show({ phase: "ready" });
  }

  /**
   * Load as much as it takes to have the message of this place here. False when
   * that could not be done, because the line is gone or a part of it does not
   * come.
   */
  async reach(place: number): Promise<boolean> {
    for (;;) {
      const { phase, earlier } = this.#shown;
      if (phase === "gone" || this.#closed) return false;
      const first = this.#placeOf(this.#chunks[0]?.ids[0]);
      if (first !== undefined && first <= place) return true;
      if (phase === "ready" && earlier !== "asking") {
        if (this.#earlier === null) return false;
        await this.loadEarlier(CHAT_LIMITS.page);
        if (this.#shown.earlier === "failed") return false;
      } else {
        await new Promise<void>((resolve) => {
          const stop = this.watch(() => {
            stop();
            resolve();
          });
        });
      }
    }
  }

  /** Only to read what is before this place. None of it stays here. */
  pageBefore(place: number, limit: number): Promise<MessagePage> {
    return this.#source.list(this.#ask(limit, place));
  }

  /** The part before the first message here. */
  async loadEarlier(limit = NEXT_PAGE): Promise<void> {
    const before = this.#earlier;
    if (before === null || this.#shown.earlier === "asking") return;
    this.#show({ earlier: "asking" });
    try {
      const page = await this.#source.list(this.#ask(limit, before));
      // Everything was replaced while it was on its way.
      if (this.#earlier !== before) return this.#show({ earlier: "idle" });
      this.#earlier = page.earlier;
      const ids: string[] = [];
      for (const message of page.messages) {
        if (!this.#entries.has(message.id)) ids.push(message.id);
        this.#store(message, page.seq);
      }
      const chunks: Chunk[] = [];
      for (let end = ids.length; end > 0; end -= CHUNK)
        chunks.unshift({
          key: this.#nextKey++,
          ids: ids.slice(Math.max(0, end - CHUNK), end),
        });
      this.#chunks = [...chunks, ...this.#chunks];
      this.#show({ earlier: "idle" });
    } catch {
      this.#show({ earlier: "failed" });
    }
  }

  // Following -------------------------------------------------------------------

  /** An event about this line, or about the session that it is in. */
  receive({ seq, kind, entity_type, entity_id, data }: Event): void {
    if (entity_type === "session") {
      if (kind !== "session.purged") return;
      // Also what is not at the end of the line, so all of it goes.
      this.#outdated = true;
      void this.load();
      return;
    }
    if (seq <= this.#seq || kind === "message.part_saved") return;
    if (entity_type === "message") this.#refresh(entity_id);
    if (entity_type === "burst") this.refreshBurst(entity_id);
    // The message that a burst answers has its place now, and so has the one
    // that came out of a thread. What a call cost names a message as well, but
    // says nothing new about it.
    const { message_id } = data;
    if (entity_type !== "burst" && entity_type !== "thread") return;
    if (typeof message_id === "string") this.#refresh(message_id);
  }

  /** An answer that did not come from here, such as that to sending. */
  put({ seq, value }: Versioned<Message>): void {
    this.#put(value, seq);
    this.#show({});
  }

  piece(piece: MessageDelta): void {
    const entry = this.#entries.get(piece.message_id);
    if (entry === undefined) {
      const early = this.#early.get(piece.message_id) ?? [];
      this.#early.set(piece.message_id, [...early, piece]);
    } else if (entry.message.state === "streaming") {
      this.#extend(entry, piece);
    }
  }

  #extend(entry: Entry, { message_id, at, text }: MessageDelta): void {
    const length = entry.text?.length ?? 0;
    if (at < length) return;
    if (at > length) {
      this.#refresh(message_id);
      return;
    }
    entry.text = (entry.text ?? "") + text;
    entry.markdown?.append(text);
    this.#undrawn.add(message_id);
    this.#drawing ??= setTimeout(() => this.#draw(), TOGETHER);
  }

  #draw(): void {
    this.#drawing = undefined;
    for (const id of this.#undrawn) {
      const entry = this.#entries.get(id);
      if (entry) entry.view = viewOf(entry);
      this.#tell(id);
    }
    this.#undrawn.clear();
  }

  #refresh(id: string): void {
    this.#askFor(id, () =>
      this.#source.message(id).then((answer) => this.put(answer)),
    );
  }

  /** Also when something about it is new that is no event and has no number. */
  refreshBurst(id: string): void {
    this.#askFor(id, () =>
      this.#source.burst(id).then((answer) => this.putBurst(answer)),
    );
  }

  /** One at a time, so that the answer that comes last is the newest. */
  #askFor(id: string, ask: () => Promise<void>): void {
    if (this.#asking.has(id)) {
      this.#asking.set(id, true);
      return;
    }
    this.#asking.set(id, false);
    ask()
      // It is in the line, so with it everything else is asked for.
      .catch(() => void this.load())
      .finally(() => {
        const again = this.#asking.get(id);
        this.#asking.delete(id);
        if (again) this.#askFor(id, ask);
      });
  }

  /** Also for the answer to a question, and to stopping it. */
  putBurst({ seq, value }: Versioned<Burst>): void {
    if (!this.#isHere(value)) return;
    const isOn = value.state === "running" || value.state === "waiting";
    const known = this.#burst;
    if (known.seq > seq) return;
    if (isOn) this.#burst = { seq, burst: value };
    // The end of one says nothing about the next one, which can be on already.
    else if (known.burst === undefined || known.burst.id === value.id)
      this.#burst = { seq, burst: undefined };
    this.#show({});
  }

  // Keeping ---------------------------------------------------------------------

  /** Not every event says which thread it is about. The answer does. */
  #isHere({
    session_id,
    thread_id,
  }: {
    session_id: string;
    thread_id: string | null;
  }): boolean {
    const { session, thread } = this.line;
    return session_id === session && thread_id === (thread ?? null);
  }

  #put(message: Message, seq: number): void {
    if (!this.#isHere(message)) return;
    const { id, place, state, body } = message;
    if (place === null) {
      if (this.#entries.has(id)) return;
      if ((this.#waiting.get(id)?.seq ?? LONG_AGO) > seq) return;
      // Deleted before it had its turn: nobody will ever see it.
      const isWaiting = state === "queued" && body !== "purged";
      this.#waiting.set(id, isWaiting ? { seq, message } : { seq });
      return;
    }
    if (this.#waiting.has(id)) this.#waiting.set(id, { seq });
    // Something happened to one that comes before what is here.
    const first = this.#placeOf(this.#chunks[0]?.ids[0]);
    if (this.#earlier !== null && first !== undefined && place < first) return;
    if (this.#store(message, seq)) this.#insert(id, place);
  }

  /** True when it was not here before. */
  #store(message: Message, seq: number): boolean {
    const { id, state } = message;
    const known = this.#entries.get(id);
    if (known && known.seq > seq) return false;
    const streaming = state === "streaming";
    let text = textIn(message.body);
    // Pieces can be further than the answer to a question that came before them.
    if (streaming && known?.text?.startsWith(text ?? "")) text = known.text;
    let markdown: Markdown | undefined;
    // What is drawn already goes on, so that nothing is drawn again.
    if (known?.markdown && text?.startsWith(known.text ?? "")) {
      markdown = known.markdown;
      const more = text.slice(known.text?.length);
      if (more !== "") markdown.append(more);
      if (!streaming) markdown.end();
    }
    const entry = { seq, message, text, markdown } as Entry;
    entry.view = viewOf(entry);
    this.#entries.set(id, entry);
    for (const piece of this.#early.get(id) ?? [])
      if (streaming) this.#extend(entry, piece);
    this.#early.delete(id);
    if (known) this.#tell(id);
    return known === undefined;
  }

  #placeOf(id: string | undefined): number | undefined {
    if (id === undefined) return undefined;
    return this.#entries.get(id)?.message.place ?? undefined;
  }

  #insert(id: string, place: number): void {
    const chunks = [...this.#chunks];
    // Almost always the last one.
    let at = chunks.length - 1;
    while (at > 0 && (this.#placeOf(chunks[at]?.ids[0]) ?? 0) > place) at--;
    const chunk = chunks[at];
    let index = chunk?.ids.length ?? 0;
    while (index > 0 && (this.#placeOf(chunk?.ids[index - 1]) ?? 0) > place)
      index--;
    const isEnd = index === chunk?.ids.length && at === chunks.length - 1;
    if (chunk === undefined || (isEnd && chunk.ids.length >= CHUNK))
      chunks.push({ key: this.#nextKey++, ids: [id] });
    else chunks[at] = { ...chunk, ids: chunk.ids.toSpliced(index, 0, id) };
    this.#chunks = chunks;
  }

  #tell(id: string): void {
    for (const watcher of [...(this.#watchers.get(id) ?? [])]) watcher();
  }

  #show(change: Partial<Shown>): void {
    const before = this.#shown.waiting;
    const waiting = [...this.#waiting.values()]
      .flatMap(({ message }) => message ?? [])
      .sort((a, b) => a.created_at - b.created_at);
    const same =
      waiting.length === before.length &&
      waiting.every((message, at) => message === before[at]);
    this.#shown = {
      ...this.#shown,
      chunks: this.#chunks,
      waiting: same ? before : waiting,
      burst: this.#burst.burst,
      more: this.#earlier !== null,
      ...change,
    };
    for (const listener of [...this.#listeners]) listener();
  }
}

/** The text is read when somebody wants to see it, and then only once. */
function viewOf(entry: Entry): View {
  const { message, text } = entry;
  let blocks: readonly Block[] | undefined;
  if (entry.markdown) blocks = entry.markdown.blocks;
  return {
    message,
    text,
    get blocks() {
      if (blocks === undefined && text !== undefined) {
        if (entry.markdown === undefined) {
          entry.markdown = new Markdown().append(entry.text ?? "");
          if (message.state !== "streaming") entry.markdown.end();
        }
        blocks = entry.markdown.blocks;
      }
      return blocks;
    },
  };
}
