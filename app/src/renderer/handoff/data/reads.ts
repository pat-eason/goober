// What of the texts for coding tools was on the screen. A text tells its tool that
// the user has read it, so nothing starts before all of it was there once. This is
// about words and not about previews: when only the branch is another one, what was
// read is still read.
//
// It is in the memory of the window and nowhere else. After the page was loaded
// again nobody knows any more, and the user reads on from the beginning.

import type { Piece } from "./pieces.ts";

const NOTHING: ReadonlySet<string> = new Set();

export class Reads {
  readonly #listeners = new Set<() => void>();
  /** By session, as sets that stay the same until something changes. */
  readonly #all = new Map<string, ReadonlySet<string>>();

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  readonly of = (session: string): ReadonlySet<string> =>
    this.#all.get(session) ?? NOTHING;

  /** Several come at once, and each of them would draw the page. */
  note(session: string, parts: readonly string[]): void {
    const known = this.of(session);
    if (parts.every((part) => known.has(part))) return;
    this.#all.set(session, new Set([...known, ...parts]));
    this.#tell();
  }

  forget(session: string): void {
    if (this.#all.delete(session)) this.#tell();
  }

  /** Some of it was deleted for good, and nobody can tell which part that is. */
  forgetAll(): void {
    this.#all.clear();
    this.#tell();
  }

  #tell(): void {
    for (const listener of [...this.#listeners]) listener();
  }
}

/** Whether all that the user has not confirmed before was on the screen. */
export const isAllRead = (
  pieces: readonly Piece[],
  read: ReadonlySet<string>,
): boolean =>
  pieces.every(
    ({ parts, isConfirmed }) =>
      isConfirmed || parts.every((part) => read.has(part)),
  );
