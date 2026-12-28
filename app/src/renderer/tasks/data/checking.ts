// An agent compares a plan with what was said in its session, when the user asks
// for that and has seen what it can cost. It can take a while, and the plan may be
// behind another tab by then, so what came of it is kept here and not on the page.
//
// It changes nothing. What comes back are suggestions like all others.

import type {
  CheckTasks,
  PreviewTaskCheck,
  TaskCheck,
  TaskCheckPreview,
  Versioned,
} from "@goober/protocol";

/** What it asks of the engine. */
export interface Source {
  preview(params: PreviewTaskCheck): Promise<Versioned<TaskCheckPreview>>;
  check(params: CheckTasks): Promise<Versioned<TaskCheck>>;
  codeOf(error: unknown): string | undefined;
}

export type Checking =
  /** What it would cost is being asked. */
  | { step: "looking" }
  /** The user has to say yes to this. */
  | { step: "asking"; preview: TaskCheckPreview; isDearer: boolean }
  | { step: "comparing"; agent: string }
  | { step: "over"; result: TaskCheck }
  /** `agent` is null when nobody was asked yet. */
  | { step: "failed"; agent: string | null; error: unknown };

export class Checks {
  readonly #source: Source;
  readonly #listeners = new Set<() => void>();
  readonly #all = new Map<string, Checking>();

  constructor(source: Source) {
    this.#source = source;
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** Undefined while nobody has asked for one in this session. */
  readonly of = (session: string): Checking | undefined =>
    this.#all.get(session);

  #set(session: string, checking: Checking | undefined): void {
    if (checking === undefined) this.#all.delete(session);
    else this.#all.set(session, checking);
    for (const listener of [...this.#listeners]) listener();
  }

  /** Say who would do it, and what that costs. Asks no agent. */
  async look(session: string, isDearer = false): Promise<void> {
    const { step } = this.of(session) ?? {};
    // Two would be two amounts.
    if (step === "looking" || (step === "comparing" && !isDearer)) return;
    const looking: Checking = { step: "looking" };
    this.#set(session, looking);
    try {
      // The conversation of the session itself, and not of one of its threads.
      const at = { session_id: session, thread_id: null };
      const { value } = await this.#source.preview(at);
      if (this.of(session) !== looking) return;
      this.#set(session, { step: "asking", preview: value, isDearer });
    } catch (error) {
      if (this.of(session) !== looking) return;
      this.#set(session, { step: "failed", agent: null, error });
    }
  }

  /** The user has seen the amount and says yes to it, and to no other. */
  async go(session: string): Promise<void> {
    const now = this.of(session);
    if (now?.step !== "asking" || now.preview.agent_id === null) return;
    const { agent_id: agent, micro_usd, on_plan } = now.preview;
    this.#set(session, { step: "comparing", agent });
    try {
      const { value } = await this.#source.check({
        session_id: session,
        thread_id: null,
        shown_micro_usd: micro_usd,
        shown_on_plan: on_plan,
      });
      this.#set(session, { step: "over", result: value });
    } catch (error) {
      if (this.#source.codeOf(error) === "price_changed")
        await this.look(session, true);
      else this.#set(session, { step: "failed", agent, error });
    }
  }

  /** The user has read what came of it, or wants none. */
  close(session: string): void {
    // What is paid for is not put away before it is there.
    if (this.of(session)?.step !== "comparing") this.#set(session, undefined);
  }
}
