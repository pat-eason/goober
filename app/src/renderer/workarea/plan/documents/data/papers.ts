// What the user is writing in the documents of a plan, and when it is saved.
//
// Nobody presses a button to save. The engine gets the text when the user pauses,
// leaves the text or the page, or closes the window. Each time is a version that is
// kept, so it is never done for each key.
//
// Somebody else can change the document meanwhile. If the user has written nothing
// since the last time it was saved, they simply get to see that. If they have, both
// texts stay, and the user says which one counts. Whatever they choose, the other
// one is a version too, so none of the two can get lost.
//
// What isn't saved yet is also in the storage of the page, with a copy in the engine
// (see nav/data/unsent-texts.ts), for when the page is loaded again or crashes, and
// for when the app does.

import type { DecisionWriter } from "@goober/protocol";

/** A document as it was at one version. The text is as somebody typed it. */
export interface Copy {
  version: number;
  title: string;
  text: string;
  by: DecisionWriter;
}

export interface Paper {
  /** It stays the same when the engine gets to know it. */
  readonly key: string;
  /** Undefined as long as only the user has it. */
  readonly id: string | undefined;
  /** It has begun here, and the user is still at it. */
  readonly isNew: boolean;
  /** The session in whose plan it is, or will be. */
  readonly plan: string;
  readonly title: string;
  readonly text: string;
  /** What the engine has of it, as far as the user has seen that. */
  readonly base: Copy | undefined;
  /** What somebody else has made of it, while the user wrote something as well. */
  readonly theirs: Copy | undefined;
  /** Whose newest text is on the screen, because the user had written nothing. */
  readonly renewed: DecisionWriter | undefined;
  /** Why it could not be saved, by its code. */
  readonly problem: string | undefined;
}

/** What it needs of the engine. Each answer is the version that there is then. */
export interface Keeper {
  create(
    plan: string,
    title: string,
    text: string,
  ): Promise<{ id: string } & Copy>;
  save(id: string, base: number, text: string): Promise<number>;
  rename(id: string, title: string): Promise<number>;
  restore(id: string, version: number, base: number): Promise<number>;
  /** As it is now. Undefined when it was deleted for good. */
  read(id: string): Promise<Copy | undefined>;
  codeOf(error: unknown): string | undefined;
}

type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

/** So long nobody types when they stop to think. */
export const PAUSE_MS = 10_000;
const SHELF = "goober.plan-text/";
const YOU: DecisionWriter = { kind: "user", agent_id: null, pairing_id: null };

/** What a new one is called until the user calls it something else. */
export const FIRST_TITLE = "Plan";

const LOST: ReadonlySet<string> = new Set(["not_connected", "connection_lost"]);

/** Whether there is anything in it that the engine doesn't have. */
export function isUnsaved({ base, title, text }: Paper): boolean {
  if (base === undefined) return text.trim() !== "" || named(title) !== "";
  return text !== base.text || isRenamed(title, base);
}

const named = (title: string): string => title.trim();
/** Without a title it keeps the one that it has. */
const isRenamed = (title: string, base: Copy): boolean =>
  named(title) !== "" && named(title) !== base.title;

export class Papers {
  readonly #keeper: Keeper;
  readonly #shelf: Shelf;
  readonly #newId: () => string;
  readonly #all = new Map<string, Paper>();
  #list: readonly Paper[] = [];
  readonly #listeners = new Set<() => void>();
  readonly #timers = new Map<string, ReturnType<typeof setTimeout>>();
  /** One thing after the other for each of them. */
  readonly #turns = new Map<string, Promise<unknown>>();
  /** So many of those are not done. */
  readonly #busy = new Map<string, number>();
  /** The newest that was heard of each document. */
  readonly #heard = new Map<string, Copy>();

  constructor(
    keeper: Keeper,
    shelf: Shelf,
    newId: () => string = () => crypto.randomUUID(),
  ) {
    this.#keeper = keeper;
    this.#shelf = shelf;
    this.#newId = newId;
    this.comeBack();
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** What is being written in this document. */
  of(id: string): Paper | undefined {
    for (const paper of this.#all.values()) if (paper.id === id) return paper;
    return undefined;
  }

  /** All of them. It is the same list until something changes. */
  readonly all = (): readonly Paper[] => this.#list;

  get(key: string): Paper | undefined {
    return this.#all.get(key);
  }

  /** Write in one that is there. */
  begin(id: string, plan: string, base: Copy): Paper {
    const there = this.of(id);
    if (there !== undefined) return there;
    const { title, text } = base;
    return this.#put({
      key: this.#newId(),
      id,
      isNew: false,
      plan,
      title,
      text,
      base,
      theirs: undefined,
      renewed: undefined,
      problem: undefined,
    });
  }

  /** The engine gets to know of it once there is something in it. */
  beginNew(plan: string, title = ""): Paper {
    return (
      this.#list.find((it) => it.isNew && it.plan === plan) ??
      this.#put({
        key: this.#newId(),
        id: undefined,
        isNew: true,
        plan,
        title,
        text: "",
        base: undefined,
        theirs: undefined,
        renewed: undefined,
        problem: undefined,
      })
    );
  }

  type(key: string, words: { title?: string; text?: string }): void {
    const paper = this.#all.get(key);
    if (paper === undefined) return;
    this.#put({ ...paper, ...words, renewed: undefined });
    clearTimeout(this.#timers.get(key));
    this.#timers.set(
      key,
      setTimeout(() => void this.save(key), PAUSE_MS),
    );
  }

  /** Save what isn't saved. False when that could not be done. */
  save(key: string): Promise<boolean> {
    clearTimeout(this.#timers.get(key));
    this.#timers.delete(key);
    return this.#inTurn(key, () => this.#save(key));
  }

  /** The user is done with it. False when it stays open, because it wasn't saved. */
  async leave(key: string): Promise<boolean> {
    let isSaved = await this.save(key);
    // They can have gone on typing while it was being saved.
    for (let paper = this.#all.get(key); isSaved && paper; ) {
      if (!isUnsaved(paper)) break;
      isSaved = await this.save(key);
      paper = this.#all.get(key);
    }
    if (isSaved) this.#drop(key);
    return isSaved;
  }

  /** The user doesn't want what they wrote. */
  discard(key: string): void {
    this.#drop(key);
  }

  /** The document says this now. */
  heard(id: string, now: Copy): void {
    const paper = this.of(id);
    if (paper === undefined) return;
    const before = this.#heard.get(paper.key);
    if (before === undefined || before.version < now.version)
      this.#heard.set(paper.key, now);
    // It can be what is being saved right now.
    if (!this.#busy.get(paper.key)) this.#settle(paper.key);
  }

  /** What the user wrote counts. What they had not seen is the version before it. */
  keepMine(key: string): Promise<boolean> {
    const paper = this.#all.get(key);
    if (paper?.theirs === undefined) return Promise.resolve(false);
    this.#put({ ...paper, base: paper.theirs, theirs: undefined });
    return this.save(key);
  }

  /**
   * What somebody else wrote counts. The user's text is saved first, so it is a
   * version, and then theirs is the newest again. Resolves to the way back.
   */
  takeTheirs(key: string): Promise<(() => Promise<void>) | undefined> {
    return this.#inTurn(key, async () => {
      const paper = this.#all.get(key);
      const { id, text, theirs } = paper ?? {};
      if (!paper || !id || text === undefined || !theirs) return undefined;
      try {
        const mine = await this.#keeper.save(id, theirs.version, text);
        const version = await this.#keeper.restore(id, theirs.version, mine);
        const { title } = theirs;
        const base = { ...theirs, version };
        const now = this.#all.get(key) ?? paper;
        this.#put({
          ...now,
          title,
          text: theirs.text,
          base,
          theirs: undefined,
          problem: undefined,
        });
        return async () => {
          await this.#keeper.restore(id, mine, version);
        };
      } catch (error) {
        await this.#failed(key, error);
        return undefined;
      }
    });
  }

  /** It is deleted for good, and so is this. */
  forget(which: { id: string } | { plan: string }): void {
    for (const { key, id, plan } of [...this.#all.values()])
      if ("id" in which ? id === which.id : plan === which.plan && !id)
        this.#drop(key);
  }

  /** There is an engine again. */
  tryAgain(): void {
    for (const { key, problem } of [...this.#all.values()])
      if (problem !== undefined && LOST.has(problem)) void this.save(key);
  }

  /** Save everything that the page before this one didn't get to save. */
  saveAll(): void {
    for (const { key } of [...this.#all.values()]) void this.save(key);
  }

  /**
   * The page goes away. Nobody can be asked any more which of two texts counts, and
   * only one of them is a version already. So the user's becomes the one after it.
   *
   * Nobody will hear either what a new document is called by the engine, and the next
   * page would make it once more. So that is left to the next one, which has its text.
   */
  goAway(): void {
    for (const { key, id, theirs } of [...this.#all.values()])
      if (theirs !== undefined) void this.keepMine(key);
      else if (id !== undefined) void this.save(key);
  }

  #inTurn<T>(key: string, job: () => Promise<T>): Promise<T> {
    this.#busy.set(key, (this.#busy.get(key) ?? 0) + 1);
    const before = this.#turns.get(key) ?? Promise.resolve();
    const mine = before.then(job).finally(() => {
      const left = (this.#busy.get(key) ?? 1) - 1;
      if (left > 0) this.#busy.set(key, left);
      else {
        this.#busy.delete(key);
        this.#turns.delete(key);
        this.#settle(key);
      }
    });
    this.#turns.set(
      key,
      mine.catch(() => {}),
    );
    return mine;
  }

  async #save(key: string): Promise<boolean> {
    const paper = this.#all.get(key);
    if (paper === undefined || !isUnsaved(paper)) return true;
    // Only the user knows which of the two counts.
    if (paper.theirs !== undefined) return false;
    const { id, plan, text, base } = paper;
    const title = named(paper.title);
    try {
      if (base === undefined || id === undefined) {
        const made = await this.#keeper.create(
          plan,
          title || FIRST_TITLE,
          text,
        );
        const { id, ...base } = made;
        this.#change(key, { id, base: { ...base, text }, problem: undefined });
        return true;
      }
      let now = base;
      if (text !== base.text) {
        const version = await this.#keeper.save(id, base.version, text);
        now = { ...now, version, text, by: YOU };
        this.#change(key, { base: now, problem: undefined });
      }
      if (isRenamed(title, now)) {
        const version = await this.#keeper.rename(id, title);
        // With a version in between, the text can be another one by now.
        if (version > now.version + 1) return await this.#look(key);
        now = { ...now, version, title, by: YOU };
      }
      this.#change(key, { base: now, problem: undefined });
      return true;
    } catch (error) {
      return this.#failed(key, error);
    }
  }

  async #failed(key: string, error: unknown): Promise<false> {
    const code = this.#keeper.codeOf(error) ?? "internal";
    if (code !== "document_changed") this.#change(key, { problem: code });
    else
      await this.#look(key).catch((error) =>
        this.#change(key, {
          problem: this.#keeper.codeOf(error) ?? "internal",
        }),
      );
    return false;
  }

  /** Somebody was faster. True when nothing has to be decided because of that. */
  async #look(key: string): Promise<boolean> {
    const paper = this.#all.get(key);
    if (paper?.id === undefined) return false;
    const now = await this.#keeper.read(paper.id);
    if (now === undefined) {
      this.#change(key, { problem: "document_not_found" });
      return false;
    }
    this.#heard.set(key, now);
    this.#settle(key);
    const then = this.#all.get(key);
    return then !== undefined && !isUnsaved(then);
  }

  /** What was heard, side by side with what the user has written. */
  #settle(key: string): void {
    const now = this.#heard.get(key);
    const paper = this.#all.get(key);
    this.#heard.delete(key);
    if (!now || !paper?.base) return;
    const { base, title, text } = paper;
    if (now.version <= Math.max(base.version, paper.theirs?.version ?? 0))
      return;
    const isMine = text !== base.text && text !== now.text;
    const next = {
      ...paper,
      // Of two titles the user's counts. It is one line, and can be seen.
      title: isRenamed(title, base) ? title : now.title,
      renewed: isMine || text === now.text ? undefined : now.by,
    };
    // The text is as it was, and only the title is another one.
    const isSame = now.text === base.text;
    if (isMine && !isSame) return void this.#put({ ...next, theirs: now });
    this.#put({
      ...next,
      text: isMine ? text : now.text,
      base: now,
      theirs: undefined,
    });
  }

  #change(key: string, change: Partial<Paper>): void {
    const paper = this.#all.get(key);
    if (paper !== undefined) this.#put({ ...paper, ...change });
  }

  #put(paper: Paper): Paper {
    this.#all.set(paper.key, paper);
    const { key, id, isNew, plan, title, text, base } = paper;
    if (isUnsaved(paper))
      this.#shelf.setItem(
        SHELF + key,
        JSON.stringify({ id, isNew, plan, title, text, base }),
      );
    else this.#shelf.removeItem(SHELF + key);
    this.#tell();
    return paper;
  }

  #drop(key: string): void {
    clearTimeout(this.#timers.get(key));
    this.#timers.delete(key);
    this.#heard.delete(key);
    this.#shelf.removeItem(SHELF + key);
    if (this.#all.delete(key)) this.#tell();
  }

  /** Take up what an earlier page has left. What this one has is newer. */
  comeBack(): void {
    const keys = Array.from({ length: this.#shelf.length }, (_, at) =>
      this.#shelf.key(at),
    );
    for (const at of keys) {
      if (!at?.startsWith(SHELF)) continue;
      const kept = JSON.parse(this.#shelf.getItem(at) ?? "null");
      if (kept === null) continue;
      const key = at.slice(SHELF.length);
      if (this.#all.has(key)) continue;
      this.#all.set(key, {
        id: undefined,
        isNew: false,
        base: undefined,
        ...kept,
        key,
        theirs: undefined,
        renewed: undefined,
        problem: undefined,
      });
    }
    this.#tell();
  }

  #tell(): void {
    this.#list = [...this.#all.values()];
    for (const listener of [...this.#listeners]) listener();
  }
}
