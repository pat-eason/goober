// What looks for a text in one thing that is on display: a terminal, a file, a
// conversation. The field for it is the same for all of them: see here.tsx.

export interface Found {
  /** How often it is there. */
  count: number;
  /** Which of them is in front, from 0 at the top. */
  at: number | undefined;
  /**
   * - `all`: this is all there is.
   * - `looking`: there can be more, and it is being looked for.
   * - `some`: there can be more, and nobody looks for it.
   */
  is: "all" | "looking" | "some";
}

export interface Finder {
  /**
   * Where one goes on: down, or up from the end, where the newest is. That is for
   * the Enter key. The buttons say where they lead.
   */
  readonly way: 1 | -1;
  /** Look for this text, and go to the next one, or with 0 to where one is. */
  go(text: string, by: 1 | -1 | 0): void;
  /** Nobody looks for anything any more. What was in front stays selected. */
  end(): void;
  /** The keyboard goes back to where the text is. */
  focus(): void;
  /** What is selected there, to look for it. */
  selected(): string;
  /** Another object when anything about it has changed. */
  readonly found: () => Found | undefined;
  readonly watch: (changed: () => void) => () => void;
}

/** What all of them do alike. */
export abstract class Finding implements Finder {
  abstract readonly way: 1 | -1;
  /** What is looked for now. Empty while nothing is. */
  protected text = "";
  #found: Found | undefined;
  readonly #listeners = new Set<() => void>();

  readonly found = (): Found | undefined => this.#found;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  abstract go(text: string, by: 1 | -1 | 0): void;
  abstract focus(): void;

  end(): void {
    this.text = "";
    this.tell(undefined);
  }

  /** On the page, a selection is the same everywhere. */
  selected(): string {
    return getSelection()?.toString() ?? "";
  }

  protected tell(next: Found | undefined): void {
    const { count, at, is } = this.#found ?? {};
    if (next?.count === count && next?.at === at && next?.is === is) return;
    this.#found = next;
    for (const listener of [...this.#listeners]) listener();
  }
}

/** The one after or before it. After the last one comes the first. */
export const beside = (at: number, by: 1 | -1, count: number): number =>
  (at + by + count) % count;
