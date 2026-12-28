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
/** Making sure takes no more of the time than one part in this many. */
const RARELY = 20;
/**
 * The same for somebody who has just come back and wants to see how it is. A busy
 * machine is slow to answer, and it is also the one that loses changes.
 */
export const BACK = 2;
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

/** All of an answer, or only what `askPart` asks for. */
type Old = "all" | "part";

export class Look<T> {
  readonly #ask: () => Promise<T>;
  readonly #isOpen: (answer: T) => boolean;
  readonly #askPart: ((answer: T) => Promise<T>) | undefined;
  readonly #listeners = new Set<() => void>();
  #seen: Seen<T> = { answer: undefined, problem: undefined, isSlow: false };
  /** What has changed since the last question. */
  #old: Old | undefined = "all";
  #isAsking = false;
  /** What was changed while it asks. */
  readonly #since: ((answer: T) => T)[] = [];
  #timer: ReturnType<typeof setTimeout> | undefined;
  #later: ReturnType<typeof setTimeout> | undefined;
  /** How often it was asked for again because the answer left something open. */
  #tries = 0;
  /** What a folder needs for one answer it gets as a rest before the next. */
  readonly #took = { all: 0, part: 0 };
  /** When the last answer to all of it came, or its problem. */
  #ended = Number.NEGATIVE_INFINITY;

  /**
   * `isOpen` is whether an answer leaves out what the engine could not find out
   * in time. Nothing in the folder has to change for the next one to have it, so
   * nobody would ask again.
   *
   * `askPart` makes a new answer from the last one, with less work for the engine.
   */
  constructor(
    ask: () => Promise<T>,
    isOpen: (answer: T) => boolean = never,
    askPart?: (answer: T) => Promise<T>,
  ) {
    this.#ask = ask;
    this.#isOpen = isOpen;
    this.#askPart = askPart;
  }

  readonly seen = (): Seen<T> => this.#seen;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    // Whoever comes back to one that had no answer hopes for one.
    if (this.#isLacking()) this.#old = "all";
    if (this.#old !== undefined) void this.#look();
    return () => {
      this.#listeners.delete(changed);
      if (this.#listeners.size > 0) return;
      clearTimeout(this.#timer);
      clearTimeout(this.#later);
      this.#timer = undefined;
    };
  };

  /** The answer can be old. While nobody looks nothing is asked. */
  refresh(old: Old = "all"): void {
    if (this.#old === "part" && old === "all") {
      // It needs a longer rest than a part.
      clearTimeout(this.#timer);
      this.#timer = undefined;
    }
    if (this.#old !== "all") this.#old = old;
    this.#tries = 0;
    if (this.#listeners.size === 0 || this.#isAsking) return;
    const [least, most] = PAUSE;
    const pause = Math.max(least, Math.min(most, this.#took[this.#old]));
    this.#timer ??= setTimeout(() => void this.#look(), pause);
  }

  /** The user doesn't want to wait for that. */
  again(): void {
    this.#old = "all";
    this.#tries = 0;
    void this.#look();
  }

  /**
   * Ask again although nobody has said that something changed: that can get lost.
   * Not when the last answer is younger than `age` in milliseconds. Whoever looks
   * at it sees nothing of this unless there is something new. A file that is gone
   * can be back, and what failed can work again, and that gets lost as well.
   */
  makeSure(age: number, rarely = RARELY): void {
    if (this.#listeners.size === 0 || this.#isAsking) return;
    // It is going to be asked, for a change or because something was left open.
    if (this.#old !== undefined || this.#isUnfinished()) return;
    const rest = Math.max(age, this.#took.all * rarely);
    if (performance.now() - this.#ended >= rest) void this.#look(true);
  }

  /**
   * Something in the answer is known to be another now. An answer that is on its
   * way can be from before, so it is told the same.
   */
  change(by: (answer: T) => T): void {
    if (this.#isAsking) this.#since.push(by);
    const { answer } = this.#seen;
    if (answer !== undefined) this.#set({ answer: by(answer) });
  }

  #isLacking(): boolean {
    return this.#seen.problem !== undefined || this.#isUnfinished();
  }

  #isUnfinished(): boolean {
    const { answer, problem } = this.#seen;
    return (
      problem === undefined && answer !== undefined && this.#isOpen(answer)
    );
  }

  /** The machine can be busy for a moment. After a few times it is not that. */
  #lookLater(): void {
    const pause = LATER[this.#tries];
    if (pause === undefined || this.#listeners.size === 0) return;
    this.#tries++;
    this.#later = setTimeout(() => {
      this.#old = "all";
      void this.#look();
    }, pause * 1_000);
  }

  async #look(isQuiet = false): Promise<void> {
    clearTimeout(this.#later);
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (this.#isAsking) return;
    this.#isAsking = true;
    const { answer } = this.#seen;
    const part =
      this.#old === "part" && answer !== undefined && this.#askPart?.(answer);
    this.#old = undefined;
    const slow = isQuiet
      ? undefined
      : setTimeout(() => this.#set({ isSlow: true }), SLOW);
    const began = performance.now();
    let next: Partial<Seen<T>>;
    try {
      // With only a part of it new, the problem with the rest is still there.
      next = part
        ? { answer: await part }
        : { answer: await this.#ask(), problem: undefined };
    } catch (problem) {
      next = { problem };
      if (isQuiet && this.#seen.problem === undefined) {
        // It can be over in a moment. If not, whoever looks hears of it then.
        next = {};
        this.#old = "all";
      }
    }
    clearTimeout(slow);
    this.#took[part ? "part" : "all"] = performance.now() - began;
    if (!part) this.#ended = performance.now();
    this.#isAsking = false;
    for (const by of this.#since.splice(0))
      if (next.answer !== undefined) next.answer = by(next.answer);
    // Less than what is there says nothing new either.
    if (isQuiet && next.answer !== undefined && this.#isOpen(next.answer))
      next = {};
    this.#set({ ...next, isSlow: false });
    if (this.#old !== undefined) this.refresh(this.#old);
    else if (next.answer !== undefined && this.#isOpen(next.answer))
      this.#lookLater();
    else this.#tries = 0;
  }

  #set(change: Partial<Seen<T>>): void {
    this.#seen = { ...this.#seen, ...change };
    for (const listener of [...this.#listeners]) listener();
  }
}
