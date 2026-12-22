// Questions that follow each other faster than their answers. One is asked at a
// time, as docs/PROTOCOL.md wants it, and of those that come meanwhile only the
// newest is asked next. So the answers come in the order of the questions.

export type Outcome<A> = { answer: A } | { error: unknown };

/** `isNewest` is false where something else was asked meanwhile. */
type Heard<Q, A> = (
  question: Q,
  outcome: Outcome<A>,
  isNewest: boolean,
) => void;

export class Latest<Q, A> {
  readonly #ask: (question: Q) => Promise<A>;
  readonly #heard: Heard<Q, A>;
  #newest: { question: Q } | undefined;
  /** The one that is being answered, as long as somebody wants to know. */
  #open: { question: Q } | undefined;
  #busy = false;

  constructor(ask: (question: Q) => Promise<A>, heard: Heard<Q, A>) {
    this.#ask = ask;
    this.#heard = heard;
  }

  ask(question: Q): void {
    this.#newest = { question };
    if (!this.#busy) void this.#go();
  }

  /** Nobody wants an answer to anything that was asked before this. */
  forget(): void {
    this.#newest = undefined;
    this.#open = undefined;
  }

  async #go(): Promise<void> {
    this.#busy = true;
    while (this.#newest !== undefined) {
      const asked = this.#newest;
      this.#open = asked;
      const outcome = await this.#answerTo(asked.question);
      if (this.#open !== asked) continue;
      const isNewest = this.#newest === asked;
      if (isNewest) this.#newest = undefined;
      this.#heard(asked.question, outcome, isNewest);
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
