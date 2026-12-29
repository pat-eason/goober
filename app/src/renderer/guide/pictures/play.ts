// Goes through the steps of a picture: by itself, each for as long as it takes to
// read, or one at a time when the user asks for the next. It knows nothing of what
// is drawn. At most one picture moves at a time, and none does without a page that
// shows it.

export interface Step {
  /** What happens, in one line. */
  says: string;
  /** In milliseconds. */
  lasts: number;
}

/** No picture takes longer. */
export const LONGEST = 8000;

export interface Shown {
  /** Which step. Undefined while it is still, and then all of it can be seen. */
  at: number | undefined;
  /** The next step comes by itself. */
  isMoving: boolean;
  /** It was seen to its end before. */
  wasSeen: boolean;
}

/** The one that somebody looks at step by step. */
let current: Play | undefined;

export class Play {
  readonly steps: readonly Step[];
  #shown: Shown = { at: undefined, isMoving: false, wasSeen: false };
  #timer: ReturnType<typeof setTimeout> | undefined;
  readonly #watching = new Set<() => void>();

  constructor(steps: readonly Step[]) {
    this.steps = steps;
  }

  readonly shown = (): Shown => this.#shown;

  readonly watch = (changed: () => void): (() => void) => {
    this.#watching.add(changed);
    return () => {
      this.#watching.delete(changed);
      if (this.#watching.size === 0) this.stop();
    };
  };

  /** From the first step, once. Without moving, `next` leads on. */
  start(isMoving: boolean): void {
    if (current !== this) current?.stop();
    current = this;
    this.#show(0, isMoving);
  }

  /** After the last step it is still again. */
  next(): void {
    const { at, isMoving } = this.#shown;
    if (at === undefined) return;
    if (at + 1 < this.steps.length) this.#show(at + 1, isMoving);
    else this.#end(true);
  }

  stop(): void {
    if (this.#shown.at !== undefined) this.#end(this.#shown.wasSeen);
  }

  #show(at: number, isMoving: boolean): void {
    clearTimeout(this.#timer);
    this.#timer = isMoving
      ? setTimeout(() => this.next(), this.steps[at]?.lasts)
      : undefined;
    this.#set({ ...this.#shown, at, isMoving });
  }

  #end(wasSeen: boolean): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (current === this) current = undefined;
    this.#set({ at: undefined, isMoving: false, wasSeen });
  }

  #set(shown: Shown): void {
    this.#shown = shown;
    for (const changed of this.#watching) changed();
  }
}

export const secondsOf = (steps: readonly Step[]): number =>
  steps.reduce((sum, { lasts }) => sum + lasts, 0) / 1000;

/** How a part of a picture is at a step. Without one, all of them are `lit`. */
export type Being = "lit" | "before" | "now" | "past";

/** It comes at the step `from`, and matters until the step `until` is over. */
export function beingAt(
  at: number | undefined,
  from: number,
  until = from,
): Being {
  if (at === undefined) return "lit";
  if (at < from) return "before";
  return at <= until ? "now" : "past";
}
