// Questions that follow each other faster than their answers. One is asked at a
// time, as docs/PROTOCOL.md wants it. Of those that come meanwhile only the
// newest is asked, and nobody hears an answer that a newer question has made old.

export type Outcome<A> = { answer: A } | { error: unknown };

export class Latest<Q, A> {
  readonly #ask: (question: Q) => Promise<A>;
  readonly #heard: (question: Q, outcome: Outcome<A>) => void;
  #newest: { question: Q } | undefined;
  #busy = false;

  constructor(
    ask: (question: Q) => Promise<A>,
    heard: (question: Q, outcome: Outcome<A>) => void,
  ) {
    this.#ask = ask;
    this.#heard = heard;
  }

  ask(question: Q): void {
    this.#newest = { question };
    if (!this.#busy) void this.#go();
  }

  /** Nobody wants an answer any more. */
  forget(): void {
    this.#newest = undefined;
  }

  async #go(): Promise<void> {
    this.#busy = true;
    while (this.#newest !== undefined) {
      const asked = this.#newest;
      const outcome = await this.#answerTo(asked.question);
      if (this.#newest !== asked) continue;
      this.#newest = undefined;
      this.#heard(asked.question, outcome);
    }
    this.#busy = false;
  }

  async #answerTo(question: Q): Promise<Outcome<A>> {
    try {
      return { answer: await this.#ask(question) };
    } catch (error) {
      return { error };
    }
  }
}
