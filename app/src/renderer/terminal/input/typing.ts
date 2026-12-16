/**
 * UTF-16 units in one request. In UTF-8 that is at most three times as many
 * bytes, and the engine takes a megabyte.
 */
const MOST_AT_ONCE = 64 * 1024;

/**
 * Sends what is typed, in the order it was typed. One request is under way at a
 * time, so a long paste goes as fast as the program reads it.
 */
export class Typing {
  readonly #write: (data: string) => Promise<unknown>;
  readonly #failed: (error: unknown) => void;
  #waiting = "";
  #busy = false;

  constructor(
    write: (data: string) => Promise<unknown>,
    failed: (error: unknown) => void,
  ) {
    this.#write = write;
    this.#failed = failed;
  }

  send(data: string): void {
    this.#waiting += data;
    if (!this.#busy) void this.#sendAll();
  }

  async #sendAll(): Promise<void> {
    this.#busy = true;
    try {
      while (this.#waiting !== "") await this.#write(this.#take());
    } catch (error) {
      // The rest would come without its beginning, and that can be a command.
      this.#waiting = "";
      this.#failed(error);
    } finally {
      this.#busy = false;
    }
  }

  #take(): string {
    let end = Math.min(MOST_AT_ONCE, this.#waiting.length);
    // Not in the middle of a character that has two halves.
    if (end < this.#waiting.length && isFirstHalf(this.#waiting, end - 1))
      end -= 1;
    const next = this.#waiting.slice(0, end);
    this.#waiting = this.#waiting.slice(end);
    // Half a character is none, and the request could not be read.
    return next.toWellFormed();
  }
}

const isFirstHalf = (text: string, at: number): boolean => {
  const code = text.charCodeAt(at);
  return code >= 0xd800 && code < 0xdc00;
};
