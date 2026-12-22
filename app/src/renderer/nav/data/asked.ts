// An answer of the engine that no event carries. It is asked for while somebody
// looks, and once more after everything that can change it.

import type { Delivery } from "../../../preload/api.ts";
import { listen } from "./workspace.ts";

export class Asked<T> {
  readonly #ask: () => Promise<T>;
  readonly #canChange: (message: Delivery) => boolean;
  /** Many events can come at once, and one answer is good for all of them. */
  readonly #togetherMs: number;
  readonly #listeners = new Set<() => void>();
  #answer: T | undefined;
  #stop: (() => void) | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #isAsking = false;
  #again = false;

  constructor(
    ask: () => Promise<T>,
    canChange: (message: Delivery) => boolean,
    togetherMs: number,
  ) {
    this.#ask = ask;
    this.#canChange = canChange;
    this.#togetherMs = togetherMs;
  }

  /** Undefined until it is known. What was known stays. */
  readonly now = (): T | undefined => this.#answer;

  /** Whether somebody has watched since, and nothing has changed it. */
  isFresh(): boolean {
    return (
      this.#answer !== undefined &&
      this.#stop !== undefined &&
      this.#timer === undefined &&
      !this.#isAsking
    );
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    if (this.#stop === undefined) {
      this.#stop = listen((message) => {
        // A new connection can have missed something.
        if (message.push === "subscribed" || this.#canChange(message))
          this.soon();
      });
      void this.#look();
    }
    return () => {
      this.#listeners.delete(changed);
      if (this.#listeners.size > 0) return;
      this.#stop?.();
      this.#stop = undefined;
      clearTimeout(this.#timer);
      this.#timer = undefined;
    };
  };

  /** One that came another way, such as with the answer to a change. */
  put(answer: T): void {
    this.#answer = answer;
    for (const listener of [...this.#listeners]) listener();
  }

  soon(): void {
    this.#timer ??= setTimeout(() => {
      this.#timer = undefined;
      void this.#look();
    }, this.#togetherMs);
  }

  async #look(): Promise<void> {
    // What is on its way can be from before this.
    this.#again = this.#isAsking;
    if (this.#isAsking) return;
    this.#isAsking = true;
    try {
      this.put(await this.#ask());
    } catch {
      // There is no connection, and `subscribed` comes once there is.
    } finally {
      this.#isAsking = false;
    }
    if (this.#again) void this.#look();
  }
}
