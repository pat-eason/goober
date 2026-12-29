// What the user has written and the engine does not have yet: one draft for each
// line of talk, and messages that are on their way.
//
// Where it is. In the storage of the app's session, with a copy in the engine: see
// nav/data/unsent-texts.ts. So a draft is there again after the window was closed,
// was loaded again or has crashed, and after the app was quit, and all windows have
// the same one. It is deleted when it is sent, when the field is emptied, and with
// the text of its session.
//
// Sending. A message leaves the field at once and is kept here until the engine
// has answered. If the engine refuses, it stays here with the reason. If the
// connection is lost before the answer, nobody knows whether the engine has the
// message. Then the engine is asked what it has, and it counts as sent if it is
// there. It is never sent a second time without the user, and then only after
// another look. Each one goes with its key as the engine's `client_id`, so even
// a look that missed it cannot make two of it: sent again, the engine answers
// with the one it has.

import type { Message, SkillRef, Versioned } from "@goober/protocol";
import { keyOf, type Line } from "./conversation.ts";

/** A message that the engine has not confirmed. */
export interface Unsent {
  readonly key: string;
  readonly text: string;
  /** What goes along with it. The engine reads it once the message is there. */
  readonly skill?: SkillRef | undefined;
  /** When it was sent, in milliseconds since 1970. */
  readonly at: number;
  /**
   * - `sending`: the answer is not here yet.
   * - `unsure`: it will not come, so somebody has to look.
   * - `failed`: the engine does not have it. `code` says why.
   */
  readonly state: "sending" | "unsure" | "failed";
  readonly code?: string;
  /** The page that sends it. */
  readonly page: string;
  /** Messages with the same text that were there before. */
  readonly before: readonly string[];
}

/** What sending needs to know of the rest of the app. */
export interface Post {
  /**
   * `client` is the message's own key. Sent again with it, the engine stores
   * nothing new and answers with the message it has.
   */
  send(
    line: Line,
    text: string,
    client: string,
    skill?: SkillRef,
  ): Promise<Versioned<Message>>;
  /** The user's newest messages in this line, waiting ones too. */
  recent(line: Line): Promise<readonly Message[]>;
  /** The code of an error, and undefined for one without. */
  codeOf(error: unknown): string | undefined;
  /** Whether a page is still there that has begun to send something. */
  isThere(page: string): Promise<boolean>;
  sent(line: Line, answer: Versioned<Message>): void;
}

/** The part of `Storage` that is used. */
export type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

const DRAFT = "goober.draft/";
const BEGUN = "goober.begun/";
const OUTBOX = "goober.outbox/";
/** The clock can be set while a message is on its way, but hardly by more. */
const SLACK = 5_000;

const NONE: readonly Unsent[] = [];

export class Outbox {
  readonly page: string;
  readonly #shelf: Shelf;
  readonly #post: Post;
  readonly #listeners = new Set<() => void>();
  /** What is on the shelf, as objects that stay the same. */
  readonly #unsent = new Map<string, readonly Unsent[]>();
  readonly #drafts = new Map<string, string>();
  /** Sending in one line waits for what was sent before. */
  readonly #queues = new Map<string, Promise<void>>();
  readonly #looking = new Map<string, Promise<void>>();
  #written: ReadonlySet<string> | undefined;

  constructor(page: string, shelf: Shelf, post: Post) {
    this.page = page;
    this.#shelf = shelf;
    this.#post = post;
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  // Drafts ----------------------------------------------------------------------

  draft(line: Line): string {
    const key = DRAFT + keyOf(line);
    return this.#drafts.get(key) ?? this.#shelf.getItem(key) ?? "";
  }

  setDraft(line: Line, text: string): void {
    const key = DRAFT + keyOf(line);
    this.#drafts.set(key, text);
    this.#keep(key, text);
    // Whoever takes away what the app began with doesn't want it.
    if (!text.startsWith(this.begun(line))) this.#keep(BEGUN + keyOf(line), "");
    this.#tell();
  }

  /**
   * What the app puts into an empty field, for the user to go on from. Until
   * they do, it is nothing that they have written: see `hasWritten`.
   */
  begin(line: Line, text: string): void {
    if (this.hasWritten(line)) return;
    this.#keep(BEGUN + keyOf(line), text);
    this.setDraft(line, text);
  }

  /** The field after what was in it is sent: as the app began it, or empty. */
  beginAgain(line: Line): void {
    this.setDraft(line, this.begun(line));
  }

  /** Whether something of the user's is in the field. */
  hasWritten(line: Line): boolean {
    const text = this.draft(line);
    return text.trim() !== "" && text !== this.begun(line);
  }

  /**
   * The sessions with a text of the user's that nobody has got: in the field, in one
   * of a thread, or sent and refused. The same set until something changes.
   */
  written(): ReadonlySet<string> {
    if (this.#written) return this.#written;
    const found = new Set<string>();
    for (let at = 0; at < this.#shelf.length; at += 1) {
      const name = this.#shelf.key(at) ?? "";
      const kind = [DRAFT, OUTBOX].find((each) => name.startsWith(each));
      if (kind === undefined) continue;
      const [session = "", thread] = name.slice(kind.length).split("/");
      const line = thread === undefined ? { session } : { session, thread };
      const isThere =
        kind === DRAFT
          ? this.hasWritten(line)
          : this.unsent(line).some(({ state }) => state === "failed");
      if (isThere) found.add(session);
    }
    this.#written = found;
    return found;
  }

  /** What the app has put there. Empty once the user has taken it out. */
  begun(line: Line): string {
    return this.#shelf.getItem(BEGUN + keyOf(line)) ?? "";
  }

  /** Put a text back into the field, after what is there. */
  addToDraft(line: Line, text: string): void {
    this.setDraft(
      line,
      this.hasWritten(line) ? `${this.draft(line)}\n\n${text}` : text,
    );
  }

  // Sending ---------------------------------------------------------------------

  /** Those of a line that have not been confirmed, the oldest first. */
  unsent(line: Line): readonly Unsent[] {
    const key = OUTBOX + keyOf(line);
    const known = this.#unsent.get(key);
    if (known) return known;
    const found = read(this.#shelf.getItem(key));
    this.#unsent.set(key, found);
    return found;
  }

  /** Takes the text. From now on it is either with the engine or here. */
  send(
    line: Line,
    text: string,
    known: Iterable<Message> = [],
    skill?: SkillRef,
  ): Promise<void> {
    const unsent: Unsent = {
      key: crypto.randomUUID(),
      text,
      ...(skill && { skill }),
      at: Date.now(),
      state: "sending",
      page: this.page,
      before: alike(known, text).map(({ id }) => id),
    };
    this.#setUnsent(line, [...this.unsent(line), unsent]);
    return this.#enqueue(line, unsent.key);
  }

  /** Once more, unless the engine turns out to have it. */
  async again(line: Line, key: string): Promise<void> {
    // It can have arrived after somebody looked, if that was very soon.
    this.#change(line, key, { state: "unsure" });
    await this.look(line);
    const unsent = this.#find(line, key);
    if (unsent?.state !== "failed") return;
    this.#change(line, key, {
      state: "sending",
      at: Date.now(),
      page: this.page,
    });
    await this.#enqueue(line, key);
  }

  discard(line: Line, key: string): void {
    this.#setUnsent(
      line,
      this.unsent(line).filter((each) => each.key !== key),
    );
  }

  #enqueue(line: Line, key: string): Promise<void> {
    const name = keyOf(line);
    const before = this.#queues.get(name) ?? Promise.resolve();
    const done = before.then(() => this.#deliver(line, key));
    this.#queues.set(name, done);
    return done;
  }

  async #deliver(line: Line, key: string): Promise<void> {
    const unsent = this.#find(line, key);
    if (unsent?.state !== "sending") return;
    try {
      const { text, skill } = unsent;
      const answer = await this.#post.send(line, text, key, skill);
      this.#post.sent(line, answer);
      this.discard(line, key);
    } catch (error) {
      const code = this.#post.codeOf(error);
      const unsure = code === undefined || code === "connection_lost";
      this.#change(line, key, {
        state: unsure ? "unsure" : "failed",
        code: code ?? "internal",
      });
    }
  }

  /**
   * Find out what became of those that nobody is sure about. Call it once there
   * is a connection again. One that a page was sending that is gone now is one
   * of them. One that another page is still sending is not.
   */
  look(line: Line): Promise<void> {
    const name = keyOf(line);
    const running = this.#looking.get(name);
    if (running) return running;
    const done = this.#look(line).finally(() => this.#looking.delete(name));
    this.#looking.set(name, done);
    return done;
  }

  async #look(line: Line): Promise<void> {
    for (const { key, state, page } of this.unsent(line))
      if (
        state === "sending" &&
        page !== this.page &&
        !(await this.#post.isThere(page))
      )
        this.#change(line, key, { state: "unsure" });
    const isUnsure = ({ state }: Unsent) => state === "unsure";
    if (!this.unsent(line).some(isUnsure)) return;
    let recent: readonly Message[];
    try {
      recent = await this.#post.recent(line);
    } catch {
      // Nobody knows yet, so it stays as it is.
      return;
    }
    const taken = new Set<string>();
    const left: Unsent[] = [];
    for (const each of this.unsent(line)) {
      if (!isUnsure(each)) {
        left.push(each);
        continue;
      }
      // The same words can have been sent twice, so each counts once.
      const found = alike(recent, each.text).find(
        ({ id, created_at }) =>
          created_at >= each.at - SLACK &&
          !each.before.includes(id) &&
          !taken.has(id),
      );
      if (found) taken.add(found.id);
      else left.push({ ...each, state: "failed", code: each.code ?? "lost" });
    }
    this.#setUnsent(line, left);
  }

  // Forgetting ------------------------------------------------------------------

  /** Everything for a session and its threads, when its text is deleted. */
  forget(session: string): void {
    const isOf = (key: string) =>
      [DRAFT, BEGUN, OUTBOX].some(
        (kind) =>
          key === kind + session || key.startsWith(`${kind}${session}/`),
      );
    const all = Array.from({ length: this.#shelf.length }, (_, at) =>
      this.#shelf.key(at),
    );
    for (const key of all) if (key && isOf(key)) this.#shelf.removeItem(key);
    for (const known of [this.#drafts, this.#unsent])
      for (const key of [...known.keys()]) if (isOf(key)) known.delete(key);
    this.#tell();
  }

  /** Another window has changed something. Without a key it is everything. */
  changed(key: string | null): void {
    if (key === null) {
      this.#drafts.clear();
      this.#unsent.clear();
    } else {
      this.#drafts.delete(key);
      this.#unsent.delete(key);
    }
    this.#tell();
  }

  #find(line: Line, key: string): Unsent | undefined {
    return this.unsent(line).find((each) => each.key === key);
  }

  #change(line: Line, key: string, change: Partial<Unsent>): void {
    this.#setUnsent(
      line,
      this.unsent(line).map((each) =>
        each.key === key ? { ...each, ...change } : each,
      ),
    );
  }

  #setUnsent(line: Line, unsent: readonly Unsent[]): void {
    const key = OUTBOX + keyOf(line);
    this.#unsent.set(key, unsent.length === 0 ? NONE : unsent);
    this.#keep(key, unsent.length === 0 ? "" : JSON.stringify(unsent));
    this.#tell();
  }

  #keep(key: string, text: string): void {
    if (text === "") {
      this.#shelf.removeItem(key);
      return;
    }
    try {
      this.#shelf.setItem(key, text);
    } catch {
      // There is room for some megabytes. Beyond that this page alone has it.
      this.#shelf.removeItem(key);
    }
  }

  #tell(): void {
    this.#written = undefined;
    for (const listener of [...this.#listeners]) listener();
  }
}

/** Messages of the user's with this text. */
const alike = (messages: Iterable<Message>, text: string): Message[] =>
  [...messages].filter(
    ({ author, body }) =>
      author === "user" &&
      body !== null &&
      body !== "purged" &&
      body.text === text,
  );

function read(stored: string | null): readonly Unsent[] {
  if (stored === null) return NONE;
  try {
    return JSON.parse(stored) as Unsent[];
  } catch {
    return NONE;
  }
}
