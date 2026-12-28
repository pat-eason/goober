// What the user is still writing, for after Goober was quit or has crashed.
//
// The parts of the app that hold such texts keep them in a storage. The one of the
// page is in memory only, on purpose (see docs/SECURITY.md): it survives a page that
// is loaded again, all windows have the same, and it is gone when the app quits. So
// this is that storage, and it gives a copy of every change to the engine. When the
// app starts, the engine gives all of it back, before anything of it is drawn.
//
// The engine takes away a text when something is deleted for good whose id is in its
// name or in the text. So whatever is written here has the id of what it is about.

/** The part of `Storage` that is used. */
export type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

export interface Text {
  name: string;
  text: string;
}

/** What it needs of the engine. */
export interface Copies {
  list(): Promise<readonly Text[]>;
  /** Null for one that there isn't any more. */
  keep(name: string, text: string | null): Promise<unknown>;
  /** Whether the engine never got this, and will take it later. */
  isLost(error: unknown): boolean;
}

/** Whoever types is never further ahead of the copy than this. */
export const BEHIND_MS = 1_000;
/** There when this storage has what the engine had when the app started. */
const IS_BACK = "goober.unsent-is-back";

export class UnsentTexts implements Shelf {
  readonly #open: () => Shelf;
  readonly #copies: Copies;
  /** Those that the engine has to be told about. */
  readonly #changed = new Set<string>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #telling: Promise<void> | undefined;

  /** The storage is opened when it is needed. */
  constructor(open: () => Shelf, copies: Copies) {
    this.#open = open;
    this.#copies = copies;
  }

  get #storage(): Shelf {
    return this.#open();
  }

  get length(): number {
    return this.#storage.length;
  }
  key(at: number): string | null {
    return this.#storage.key(at);
  }
  getItem(name: string): string | null {
    return this.#storage.getItem(name);
  }

  setItem(name: string, text: string): void {
    try {
      this.#storage.setItem(name, text);
    } finally {
      this.#later(name);
    }
  }

  removeItem(name: string): void {
    // Much is taken away here that was never there.
    if (this.#storage.getItem(name) === null) return;
    this.#storage.removeItem(name);
    this.#later(name);
  }

  /** All names that begin like this. */
  names(start: string): string[] {
    const all = Array.from({ length: this.length }, (_, at) => this.key(at));
    return all.flatMap((name) => (name?.startsWith(start) ? [name] : []));
  }

  /**
   * Get what there was when the app was closed. True when this has changed anything:
   * then whoever has read this storage before has to do so again. Only the first page
   * of the app does it. What a page has already is newer.
   */
  async bringBack(): Promise<boolean> {
    if (this.#isBack()) return false;
    const texts = await this.#copies.list();
    // Another window can have been faster.
    if (this.#isBack()) return false;
    this.#storage.setItem(IS_BACK, "yes");
    let hasChanged = false;
    for (const { name, text } of texts) {
      if (this.#storage.getItem(name) !== null || this.#changed.has(name))
        continue;
      try {
        this.#storage.setItem(name, text);
        hasChanged = true;
      } catch {
        // There is no more room. The engine still has it.
      }
    }
    return hasChanged;
  }

  /** Tell the engine now. For when it is there again, and for tests. */
  async tell(): Promise<void> {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    // One after the other, so that an older text never comes after a newer one.
    this.#telling ??= this.#tell().finally(() => {
      this.#telling = undefined;
    });
    await this.#telling;
  }

  /** The page goes away. Nobody waits for an answer any more. */
  tellAtOnce(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    for (const name of this.#changed)
      void this.#copies
        .keep(name, this.#storage.getItem(name))
        .catch(() => undefined);
    this.#changed.clear();
  }

  #isBack(): boolean {
    return this.#storage.getItem(IS_BACK) !== null;
  }

  #later(name: string): void {
    this.#changed.add(name);
    // Not a new pause for each key, or whoever types without a pause has no copy.
    this.#timer ??= setTimeout(() => void this.tell(), BEHIND_MS);
  }

  async #tell(): Promise<void> {
    for (const name of this.#changed) {
      this.#changed.delete(name);
      try {
        await this.#copies.keep(name, this.#storage.getItem(name));
      } catch (error) {
        // It is told again when there is an engine. Any other reason is one that
        // would be the same the next time.
        if (!this.#copies.isLost(error)) continue;
        this.#changed.add(name);
        return;
      }
    }
  }
}
