// Asks the engine while somebody types. What was found before stays until there
// is something newer to show, so that the list does not go blank at each key.

import type { SearchQuery, SearchResults } from "@goober/protocol";
import { Latest, type Outcome } from "./latest.ts";
import { ENGINE_KINDS, type Kind, MOST } from "./results.ts";
import { typedWords } from "./words.ts";

/** What somebody looks for right now. */
export interface Wanted {
  text: string;
  /** The kind that the list is narrowed to. */
  only?: Kind | undefined;
}

/** What there is to show, and for which words. */
export interface Found extends Wanted {
  /** Missing where the engine has nothing to say, or has not said it. */
  results?: SearchResults;
  /**
   * Why it hasn't. `late`: it takes longer than usual. `offline`: there is no
   * engine right now. `failed`: `error` says why.
   */
  missing?: "late" | "offline" | "failed";
  error?: unknown;
}

/** Nobody notices that the list waits this long. After that it says so. */
export const LATE = 200;
/** Before it is tried again by itself. */
export const PAUSE = 1_000;

const isSame = (a: Wanted, b: Wanted): boolean =>
  a.text === b.text && a.only === b.only;

const NO_ENGINE = ["not_connected", "connection_lost"];

export class Finder {
  readonly #latest: Latest<Wanted, SearchResults>;
  readonly #listeners = new Set<() => void>();
  #wanted: Wanted = { text: "" };
  #found: Found = { text: "" };
  #connected = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Whether the timer is the one that says it takes longer. */
  #late = false;

  constructor(ask: (query: SearchQuery) => Promise<SearchResults>) {
    this.#latest = new Latest(
      ({ text, only }) =>
        ask(
          only === undefined || only === "setting"
            ? { text, kinds: [...ENGINE_KINDS] }
            : { text, kinds: [only], limit: MOST },
        ),
      (wanted, outcome, isNewest) =>
        isNewest
          ? this.#hear(wanted, outcome)
          : this.#hearOvertaken(wanted, outcome),
    );
  }

  readonly found = (): Found => this.#found;

  readonly watch = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  };

  want(wanted: Wanted): void {
    if (isSame(wanted, this.#wanted)) return;
    this.#wanted = wanted;
    this.#go();
  }

  /** Whether there is an engine to ask. */
  connected(is: boolean): void {
    if (is === this.#connected) return;
    this.#connected = is;
    this.#go();
  }

  /** Ask the same again, because there can be more by now. */
  again(): void {
    this.#go();
  }

  /** Nothing of what was typed or found is kept. */
  forget(): void {
    this.#stop();
    this.#latest.forget();
    this.#wanted = { text: "" };
    this.#show({ text: "" });
  }

  #go(): void {
    const wanted = this.#wanted;
    const isLocal =
      wanted.only === "setting" || typedWords(wanted.text).length === 0;
    if (isLocal || !this.#connected) {
      this.#stop();
      this.#latest.forget();
      this.#show(isLocal ? wanted : { ...wanted, missing: "offline" });
      return;
    }
    this.#latest.ask(wanted);
    if (isSame(this.#found, wanted)) this.#stop();
    // The engine is behind already, so there is nothing better to wait for.
    else if (this.#found.missing === "late") this.#sayLate();
    // From the first key that the list doesn't follow. If each key began anew,
    // somebody who types without a pause would look at an old list all the time.
    else if (!this.#late) this.#wait();
  }

  #wait(): void {
    this.#stop();
    this.#late = true;
    this.#timer = setTimeout(() => this.#sayLate(), LATE);
  }

  #sayLate(): void {
    this.#stop();
    this.#show({ ...this.#wanted, missing: "late" });
  }

  #stop(): void {
    clearTimeout(this.#timer);
    this.#late = false;
  }

  #hear(wanted: Wanted, outcome: Outcome<SearchResults>): void {
    this.#stop();
    if ("answer" in outcome) {
      this.#show({ ...wanted, results: outcome.answer });
      return;
    }
    const { error } = outcome;
    const isGone = NO_ENGINE.includes((error as { code?: string }).code ?? "");
    this.#show({
      ...wanted,
      missing: isGone ? "offline" : "failed",
      ...(isGone ? {} : { error }),
    });
    this.#timer = setTimeout(() => this.#go(), PAUSE);
  }

  /**
   * The next key was faster. What was found is newer than what is shown, so the
   * list follows whoever types. It never takes the place of a list that is about
   * what they want now.
   */
  #hearOvertaken(wanted: Wanted, outcome: Outcome<SearchResults>): void {
    if (!("answer" in outcome) || wanted.only !== this.#wanted.only) return;
    if (isSame(this.#found, this.#wanted)) return;
    this.#show({ ...wanted, results: outcome.answer });
    if (isSame(wanted, this.#wanted)) this.#stop();
    else this.#wait();
  }

  #show(found: Found): void {
    this.#found = found;
    for (const listener of this.#listeners) listener();
  }
}
