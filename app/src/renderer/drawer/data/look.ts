// One question about a folder, asked while somebody looks at the answer, and
// again when the answer can be old. The last answer stays until there is a new
// one, and whoever shows it can tell that a new one takes long or didn't come.

export interface Seen<T> {
  /** Undefined until there is one. */
  answer: T | undefined;
  /** Why there is no newer answer than that. Undefined when there is none. */
  problem: unknown;
  /** It has been asked for a while now, so the answer can be an old one. */
  isSlow: boolean;
}

/** Milliseconds until it counts as slow. */
const SLOW = 1_000;
/** The shortest and the longest pause between two questions, in milliseconds. */
const PAUSE = [100, 5_000] as const;
/** Seconds before each time that an answer is asked for again to be complete. */
const LATER = [2, 4, 8, 16, 30];

/** Lets only so many questions go at once. The engine has others to answer. */
export class Turns {
  readonly #most: number;
  readonly #waiting: (() => void)[] = [];
  #running = 0;

  constructor(most: number) {
    this.#most = most;
  }

  async take<T>(job: () => Promise<T>): Promise<T> {
    if (this.#running >= this.#most)
      await new Promise<void>((go) => this.#waiting.push(go));
    else this.#running++;
    try {
      return await job();
    } finally {
      const next = this.#waiting.shift();
      if (next) next();
      else this.#running--;
    }
  }
}

const never = (): boolean => false;

export class Look<T> {
  readonly #ask: () => Promise<T>;
  readonly #isOpen: (answer: T) => boolean;
  readonly #listeners = new Set<() => void>();
  #seen: Seen<T> = { answer: undefined, problem: undefined, isSlow: false };
  /** Something has changed since the last question. */
  #isOld = true;
  #isAsking = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #later: ReturnType<typeof setTimeout> | undefined;
  /** How often it was asked for again because the answer left something open. */
  #tries = 0;
  /** What a folder needs for one answer it gets as a rest before the next. */
  #took = 0;

  /**
   * `isOpen` is whether an answer leaves out what the engine could not find out
   * in time. Nothing in the folder has to change for the next one to have it, so
   * nobody would ask again.
   */
  constructor(ask: () => Promise<T>, isOpen: (answer: T) => boolean = never) {
    this.#ask = ask;
    this.#isOpen = isOpen;
  }

  readonly seen = (): Seen<T> => this.#seen;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    // Whoever comes back to one that had no answer hopes for one.
    if (this.#isOld || this.#isLacking()) void this.#look();
    return () => {
      this.#listeners.delete(changed);
      if (this.#listeners.size > 0) return;
      clearTimeout(this.#timer);
      clearTimeout(this.#later);
      this.#timer = undefined;
    };
  };

  /** The answer can be old. While nobody looks nothing is asked. */
  refresh(): void {
    this.#isOld = true;
    this.#tries = 0;
    if (this.#listeners.size === 0 || this.#isAsking) return;
    const [least, most] = PAUSE;
    const pause = Math.max(least, Math.min(most, this.#took));
    this.#timer ??= setTimeout(() => void this.#look(), pause);
  }

  /** The user doesn't want to wait for that. */
  again(): void {
    this.#isOld = true;
    this.#tries = 0;
    void this.#look();
  }

  /** Something in the answer is known to be another now. */
  change(by: (answer: T) => T): void {
    const { answer } = this.#seen;
    if (answer !== undefined) this.#set({ answer: by(answer) });
  }

  #isLacking(): boolean {
    const { answer, problem } = this.#seen;
    return (
      problem !== undefined || (answer !== undefined && this.#isOpen(answer))
    );
  }

  /** The machine can be busy for a moment. After a few times it is not that. */
  #lookLater(): void {
    const pause = LATER[this.#tries];
    if (pause === undefined || this.#listeners.size === 0) return;
    this.#tries++;
    this.#later = setTimeout(() => void this.#look(), pause * 1_000);
  }

  async #look(): Promise<void> {
    clearTimeout(this.#later);
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (this.#isAsking) return;
    this.#isAsking = true;
    this.#isOld = false;
    const slow = setTimeout(() => this.#set({ isSlow: true }), SLOW);
    const began = performance.now();
    let next: Partial<Seen<T>>;
    try {
      next = { answer: await this.#ask(), problem: undefined };
    } catch (problem) {
      next = { problem };
    }
    clearTimeout(slow);
    this.#took = performance.now() - began;
    this.#isAsking = false;
    this.#set({ ...next, isSlow: false });
    if (this.#isOld) this.refresh();
    else if (next.answer !== undefined && this.#isOpen(next.answer))
      this.#lookLater();
    else this.#tries = 0;
  }

  #set(change: Partial<Seen<T>>): void {
    this.#seen = { ...this.#seen, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
