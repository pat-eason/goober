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

export class Look<T> {
  readonly #ask: () => Promise<T>;
  readonly #listeners = new Set<() => void>();
  #seen: Seen<T> = { answer: undefined, problem: undefined, isSlow: false };
  /** Something has changed since the last question. */
  #isOld = true;
  #isAsking = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** What a folder needs for one answer it gets as a rest before the next. */
  #took = 0;

  constructor(ask: () => Promise<T>) {
    this.#ask = ask;
  }

  readonly seen = (): Seen<T> => this.#seen;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    // Whoever comes back to one that had no answer hopes for one.
    if (this.#isOld || this.#seen.problem !== undefined) void this.#look();
    return () => {
      this.#listeners.delete(changed);
      if (this.#listeners.size > 0) return;
      clearTimeout(this.#timer);
      this.#timer = undefined;
    };
  };

  /** The answer can be old. While nobody looks nothing is asked. */
  refresh(): void {
    this.#isOld = true;
    if (this.#listeners.size === 0 || this.#isAsking) return;
    const [least, most] = PAUSE;
    const pause = Math.max(least, Math.min(most, this.#took));
    this.#timer ??= setTimeout(() => void this.#look(), pause);
  }

  /** The user doesn't want to wait for that. */
  again(): void {
    this.#isOld = true;
    void this.#look();
  }

  /** Something in the answer is known to be another now. */
  change(by: (answer: T) => T): void {
    const { answer } = this.#seen;
    if (answer !== undefined) this.#set({ answer: by(answer) });
  }

  async #look(): Promise<void> {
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
  }

  #set(change: Partial<Seen<T>>): void {
    this.#seen = { ...this.#seen, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
