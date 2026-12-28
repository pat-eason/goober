// What somebody is writing about lines of files. It is here and not in the field,
// so nothing of it goes away with the field: not with another tab, not with a file
// that changes below it, and not with an engine that doesn't answer.
//
// The engine has it as a draft a moment after it was written, and right away when
// somebody leaves the field. So it is also there after a restart. Whoever writes
// notices nothing of that. When the engine doesn't take it, the field stays with
// the reason, and it is tried again once there is a connection.
//
// Another window can have changed or deleted the same comment meanwhile. Then what
// was written here becomes one of its own, and nobody's text is written over.

import type {
  AddReviewComment,
  ReviewComment,
  ReviewPlace,
  UpdateReviewComment,
} from "@goober/protocol";

/** How long something can be here alone, in milliseconds. */
const SOON_MS = 1_000;

export interface Writing {
  /** Stays the same for as long as it is here. */
  readonly key: string;
  readonly folder: string;
  readonly place: ReviewPlace;
  /** Null for a file that may contain secrets. */
  readonly quote: string | null;
  readonly text: string;
  /** What the engine calls it: see `client_id`. */
  readonly client: string;
  /** What the engine has of it. Undefined until it has something. */
  readonly stored: ReviewComment | undefined;
  /** The engine still has what it said while it was being written. */
  readonly hasOlder: boolean;
  /** There is a field for it. Without one it is on its way to the engine. */
  readonly isOpen: boolean;
  /** How often the user has gone to it, to write. */
  readonly times: number;
  /** Why the engine didn't take it. */
  readonly problem: unknown;
}

export interface Engine {
  add(params: AddReviewComment): Promise<ReviewComment>;
  update(params: UpdateReviewComment): Promise<ReviewComment>;
  delete(comment: ReviewComment): Promise<unknown>;
  /** The code of an error, and undefined for one without. */
  codeOf(error: unknown): string | undefined;
  /** What was written became a comment of its own. */
  split(): void;
}

const NONE: readonly Writing[] = [];
/** Another window was here first, or has sent it. */
const NOT_OURS = [
  "comment_changed",
  "comment_not_found",
  "comment_done",
  "comment_queued",
  "comment_sent",
];

/** Whether both are about the same lines. */
export const isSame = (a: ReviewPlace, b: ReviewPlace): boolean =>
  a.path === b.path &&
  a.side === b.side &&
  a.start_line === b.start_line &&
  a.end_line === b.end_line;

export class Pad {
  readonly #engine: Engine;
  readonly #newId: () => string;
  readonly #all = new Map<string, Writing>();
  /** By folder, as lists that stay the same until something changes. */
  #lists = new Map<string, readonly Writing[]>();
  readonly #listeners = new Set<() => void>();
  readonly #timers = new Map<string, ReturnType<typeof setTimeout>>();
  /** Those that are on the page. */
  readonly #fields = new Set<string>();
  /** The one that is to get the keyboard. */
  #asked: string | undefined;
  /** One thing after the other for each of them. */
  readonly #turns = new Map<string, Promise<void>>();

  constructor(engine: Engine, newId: () => string = () => crypto.randomUUID()) {
    this.#engine = engine;
    this.#newId = newId;
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  readonly in = (folder: string): readonly Writing[] =>
    this.#lists.get(folder) ?? NONE;

  /** The one with a field. There is one at a time. */
  open(): Writing | undefined {
    return [...this.#all.values()].find(({ isOpen }) => isOpen);
  }

  /** Write about some lines. Whatever else was being written is kept. */
  begin(
    folder: string,
    place: ReviewPlace,
    quote: string | null,
    stored?: ReviewComment,
  ): void {
    const there = [...this.#all.values()].find(
      (it) =>
        it.folder === folder &&
        (stored ? it.stored?.id === stored.id : isSame(it.place, place)),
    );
    for (const { key, isOpen } of [...this.#all.values()])
      if (isOpen && key !== there?.key) void this.close(key);
    if (there) {
      this.#asked = there.key;
      this.#set({ ...there, isOpen: true, times: there.times + 1 });
      return;
    }
    const client = this.#newId();
    // What is shown of it is called the same before and after.
    const known = stored && (stored.client_id ?? stored.id);
    const key = known === undefined || this.#all.has(known) ? client : known;
    this.#asked = key;
    this.#set({
      key,
      folder,
      place,
      quote,
      text: stored?.body ?? "",
      client,
      stored,
      hasOlder: false,
      isOpen: true,
      times: 1,
      problem: undefined,
    });
  }

  /**
   * Whether its field is to have the keyboard now, once for each time that the user
   * goes to it. A field can also be there again because of a tab, or because the
   * engine didn't take what is in it, and then the keyboard stays where it is.
   */
  takesKeys(key: string): boolean {
    if (this.#asked !== key) return false;
    this.#asked = undefined;
    return true;
  }

  edit(folder: string, comment: ReviewComment): void {
    this.begin(folder, comment.place, comment.quote, comment);
  }

  type(key: string, text: string): void {
    const it = this.#all.get(key);
    if (it === undefined || it.text === text) return;
    this.#set({ ...it, text });
    if (this.#timers.has(key)) return;
    const later = setTimeout(() => {
      this.#timers.delete(key);
      void this.#next(key, () => this.#store(key, true));
    }, SOON_MS);
    this.#timers.set(key, later);
  }

  /** The user has gone somewhere else and can come back to it. */
  keep(key: string): Promise<void> {
    this.#stopTimer(key);
    return this.#next(key, () => this.#store(key, true));
  }

  /**
   * Its field is on the page, until what comes back is called. With nothing in it
   * there is no reason for it to be there again later.
   */
  hold(key: string): () => void {
    this.#fields.add(key);
    return () => {
      this.#fields.delete(key);
      queueMicrotask(() => {
        const it = this.#all.get(key);
        if (!it?.isOpen || this.#fields.has(key)) return;
        void (it.text.trim() === "" ? this.close(key) : this.keep(key));
      });
    };
  }

  /** The user is done with it. Without a text there is no comment. */
  close(key: string): Promise<void> {
    const it = this.#all.get(key);
    if (it === undefined) return Promise.resolve();
    this.#stopTimer(key);
    this.#set({ ...it, isOpen: false });
    return this.#next(key, async () => {
      const now = this.#all.get(key);
      // The user came back to it before it was its turn.
      if (now === undefined || now.isOpen) return;
      if (now.text.trim() === "") return this.#leave(now);
      if (!(await this.#store(key, false))) return;
      if (this.#all.get(key)?.isOpen === false) this.#forget(key);
    });
  }

  /** Take it away with everything that the engine has of it. */
  remove(key: string): Promise<void> {
    const it = this.#all.get(key);
    if (it === undefined) return Promise.resolve();
    this.#stopTimer(key);
    this.#set({ ...it, text: "", isOpen: false });
    return this.#next(key, async () => {
      const now = this.#all.get(key);
      if (now) await this.#leave(now);
    });
  }

  /**
   * Once the engine has all of a folder. Whether it does: what it didn't take has
   * its field again, with the reason.
   */
  async settled(folder: string): Promise<boolean> {
    const keys = this.in(folder).map(({ key }) => key);
    await Promise.all(keys.map((key) => this.close(key)));
    return this.in(folder).length === 0;
  }

  /** There is a connection again, or the window is about to go. */
  keepAll(): void {
    for (const { key, isOpen } of [...this.#all.values()])
      void (isOpen ? this.keep(key) : this.close(key));
  }

  /** Those that something is being written about. */
  folders(): string[] {
    return [...this.#lists.keys()];
  }

  /** The folder is gone for good, and what was written about it with it. */
  forget(folder: string): void {
    for (const { key } of this.in(folder)) {
      this.#stopTimer(key);
      this.#forget(key);
    }
  }

  /** Whether the engine has it as it is now. */
  async #store(key: string, writing: boolean): Promise<boolean> {
    for (;;) {
      const it = this.#all.get(key);
      if (it === undefined || it.text.trim() === "") return false;
      const { folder, place, quote, client, text, stored } = it;
      // Once more at the end, so that nothing stays of what it said before.
      if (stored?.body === text && (writing || !it.hasOlder)) return true;
      try {
        const comment = await (stored === undefined
          ? this.#engine.add({
              workspace_id: folder,
              client_id: client,
              place,
              body: text,
              ...(quote !== null && { quote }),
            })
          : this.#engine.update({
              id: stored.id,
              body: text,
              revision: stored.revision,
              ...(writing && { writing }),
            }));
        const hasOlder = writing && stored !== undefined;
        this.#change(key, { stored: comment, problem: undefined, hasOlder });
        // An answer that got lost can have been about less than this.
        if (writing && comment.body === text) return true;
        if (comment.body === this.#all.get(key)?.text) return true;
      } catch (error) {
        const code = this.#engine.codeOf(error);
        if (stored !== undefined && NOT_OURS.includes(code ?? "")) {
          // All of it was there before that, so nothing is lost.
          if (stored.body === text) return true;
          this.#change(key, { stored: undefined, client: this.#newId() });
          this.#engine.split();
          continue;
        }
        this.#change(key, { problem: error, isOpen: true });
        return false;
      }
    }
  }

  /** Nothing is left of its text. */
  async #leave({ key, stored }: Writing): Promise<void> {
    if (stored)
      try {
        await this.#engine.delete(stored);
      } catch (error) {
        if (this.#engine.codeOf(error) !== "comment_not_found") {
          this.#change(key, {
            text: stored.body,
            problem: error,
            isOpen: true,
          });
          return;
        }
      }
    if (this.#all.get(key)?.isOpen === false) this.#forget(key);
  }

  #next(key: string, job: () => Promise<unknown>): Promise<void> {
    const before = this.#turns.get(key) ?? Promise.resolve();
    const done = before.then(job).then(() => {
      if (this.#turns.get(key) === done) this.#turns.delete(key);
    });
    this.#turns.set(key, done);
    return done;
  }

  #stopTimer(key: string): void {
    clearTimeout(this.#timers.get(key));
    this.#timers.delete(key);
  }

  #change(key: string, change: Partial<Writing>): void {
    const it = this.#all.get(key);
    if (it) this.#set({ ...it, ...change });
  }

  #set(it: Writing): void {
    this.#all.set(it.key, it);
    this.#tell();
  }

  #forget(key: string): void {
    if (this.#all.delete(key)) this.#tell();
  }

  #tell(): void {
    this.#lists = Map.groupBy(this.#all.values(), ({ folder }) => folder);
    for (const listener of [...this.#listeners]) listener();
  }
}
