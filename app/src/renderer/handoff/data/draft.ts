// A text for a coding tool that an agent writes from all that was said, once the user
// has seen who writes it and who pays for that. This is how far one session is with
// it, and knows nothing of the page.
//
// - Nothing is sent without `write`, which says back to the engine what the user was
//   shown. With anything else it sends nothing either.
// - What comes back takes the place of the text only when that is as it was at the
//   click. Otherwise it waits beside it. Nothing is lost in either case: what isn't on
//   the page is in `others`, and one click puts it there.
// - The engine gives the text to the window that has asked for it and keeps none. When
//   that window is gone nobody gets it any more, so nobody has to pay for more of it.

import type {
  Cost,
  DraftHandoff,
  DraftTakenOff,
  HandoffDrafted,
  HandoffDrafting,
  HandoffDraftOffer,
  HandoffDraftPrice,
  HandoffDraftRunning,
  PlanDocumentMarks,
  PriceHandoffDraft,
  WhyUnfinished,
} from "@goober/protocol";
import { type Brief, type Briefs, doneWriting, type Kept } from "./briefs.ts";

/** What a text of an agent's was made from. */
export interface WrittenFrom {
  messages: number;
  /** The ids of all that it can repeat. It goes when one of those is deleted. */
  made_from: readonly string[];
  left_out: number;
  marks: PlanDocumentMarks;
  taken_off: DraftTakenOff | null;
  cost: Cost | null;
}

/** Without a text there was none on the page, only the tasks. */
export interface Other {
  brief?: Brief | undefined;
}

export interface Asked {
  id: string;
  /** The page of the app that waits for the answer. */
  page: string;
  /** What the user was shown when they clicked. */
  offer: HandoffDraftOffer;
  /** Undefined in the main line. */
  thread?: string | undefined;
  at: number;
  /** What was on the page. */
  stood: string;
}

/** Why there is no text. */
export type End = { agent: string } & (
  | {
      is: "unfinished";
      why: WhyUnfinished;
      problem: string | null;
      /** Null when it was free. */
      cost: Cost | null;
    }
  /** Nothing was sent. */
  | { is: "refused"; code: string; provider: string }
  /** Nobody was there any more to get it: the window, or the connection. */
  | { is: "closed" | "lost" }
);

/** What is kept of it beside the text. */
export interface Drafting {
  /** Who the user has chosen to write. */
  writer?: string | undefined;
  asked?: Asked | undefined;
  /** What isn't on the page, the last one first. */
  others?: readonly Other[] | undefined;
  /** The first of them came from an agent while the user was at something else. */
  isLate?: boolean | undefined;
  end?: End | undefined;
}

export interface DraftState {
  /**
   * What it can cost with each agent that can write, first the one that the engine
   * names. Undefined until that is known.
   */
  offers: readonly HandoffDraftOffer[] | undefined;
  /** What is being written from this conversation now, whoever has asked for it. */
  running: HandoffDraftRunning | undefined;
  /** The user wants it to end. */
  isStopping: boolean;
}

/** The conversation that is on the page, and who is in it. */
export interface Line {
  thread: string | undefined;
  agents: readonly string[];
}

/** What there is to say when nobody looks at the page. */
export type Told =
  | { is: "written" | "unfinished"; agent: string }
  /** A build has started with the text that was there. */
  | { is: "dropped"; agent: string; cost: Cost | null };

/** What this needs of the rest of the app. */
export interface DraftEngine {
  price(at: PriceHandoffDraft): Promise<{ value: HandoffDraftPrice }>;
  draft(yes: DraftHandoff): Promise<{ value: HandoffDrafted }>;
  stop(draft_id: string): Promise<unknown>;
  codeOf(error: unknown): string;
  /** This page, and whether another one is still there. */
  page: string;
  isThere(page: string): Promise<boolean>;
  /** Somebody can see the page. */
  isSeen(): boolean;
  /** A build is starting with what is on the page. */
  isFixed(): boolean;
  tell(told: Told): void;
}

const NOTHING: DraftState = {
  offers: undefined,
  running: undefined,
  isStopping: false,
};

const standing = ({ brief, writing, offered }: Kept): string =>
  JSON.stringify([brief, writing, offered]);

/** Whether what an agent writes now is to take the place of what is there. */
export const isInPlace = (kept: Kept): boolean =>
  kept.writing === undefined && standing(kept) === kept.draft?.asked?.stood;

/** An agent wrote it, and the user has not touched it. */
const isUntouched = ({ brief }: Other): boolean =>
  brief?.from?.draft !== undefined && !brief.isChanged;

/**
 * With `brief` as the text. What was there is the first of the others. Of those that
 * only agents have written the last one is enough.
 */
export function withText(kept: Kept, brief: Brief | undefined): Partial<Kept> {
  const was: Kept = { ...kept, ...doneWriting(kept) };
  const others = (kept.draft?.others ?? []).filter(
    (it) => it.brief !== brief && !(isUntouched(it) && isUntouched(was)),
  );
  return {
    brief,
    writing: undefined,
    offered: undefined,
    isEmpty: brief === undefined ? true : undefined,
    draft: {
      ...kept.draft,
      others: [{ brief: was.brief }, ...others],
      isLate: undefined,
      end: undefined,
    },
  };
}

export class Draft {
  readonly #session: string;
  readonly #engine: DraftEngine;
  readonly #briefs: Briefs;
  readonly #listeners = new Set<() => void>();
  #state = NOTHING;
  #line: Line | undefined;
  #round = 0;
  /** What this window waits for. */
  readonly #mine = new Set<string>();
  /** A build has started without waiting for it. */
  readonly #dropped = new Set<string>();
  /** Its answer was lost with the connection, and it may still be going on. */
  #lost: string | undefined;

  constructor(session: string, engine: DraftEngine, briefs: Briefs) {
    this.#session = session;
    this.#engine = engine;
    this.#briefs = briefs;
  }

  readonly state = (): DraftState => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  #set(change: Partial<DraftState>): void {
    this.#state = { ...this.#state, ...change };
    for (const listener of [...this.#listeners]) listener();
  }

  get #kept(): Kept {
    return this.#briefs.of(this.#session);
  }

  #change(change: Partial<Drafting>, rest: Partial<Kept> = {}): void {
    const draft = { ...this.#kept.draft, ...change };
    this.#briefs.change(this.#session, { ...rest, draft });
  }

  // What it would cost ------------------------------------------------------------

  /** This is the conversation that somebody looks at. */
  want(line: Line): void {
    if (line.thread !== this.#line?.thread)
      this.#set({ offers: undefined, running: undefined });
    this.#line = line;
    void this.look();
  }

  /** Ask who could write it and what for. Asks no agent. */
  async look(): Promise<void> {
    const line = this.#line;
    if (line === undefined) return;
    this.#round += 1;
    const round = this.#round;
    const at = {
      session_id: this.#session,
      ...(line.thread !== undefined && { thread_id: line.thread }),
    };
    try {
      const { offer, running } = (await this.#engine.price(at)).value;
      const others = line.agents.filter(
        (agent) => offer !== null && agent !== offer.agent_id,
      );
      const rest = await Promise.all(
        others.map(async (agent_id) => {
          const { value } = await this.#engine.price({ ...at, agent_id });
          return value.offer;
        }),
      );
      if (round !== this.#round) return;
      this.#set({
        running: running ?? undefined,
        offers: [offer, ...rest].filter(
          // Whoever can't write is answered for with somebody who can.
          (it, place) =>
            it !== null && (place === 0 || it.agent_id === others[place - 1]),
        ) as HandoffDraftOffer[],
      });
      await this.#checkAsked();
    } catch {
      // What was there stays. It is asked for again once there is a connection.
    }
  }

  /** Nobody gets what a page has asked for that isn't there any more. */
  async #checkAsked(): Promise<void> {
    const { asked } = this.#kept.draft ?? {};
    if (!asked || this.#mine.has(asked.id)) return;
    if (await this.#engine.isThere(asked.page)) return;
    if (!this.#isAsked(asked)) return;
    const { agent_id: agent } = asked.offer;
    const { running } = this.#state;
    if (running?.agent_id === agent) void this.#stopOne(running.id);
    this.#end({ is: "closed", agent });
  }

  // Writing -----------------------------------------------------------------------

  choose(writer: string): void {
    this.#change({ writer });
  }

  /** The user has seen this offer, and has clicked on it. */
  async write(offer: HandoffDraftOffer): Promise<void> {
    const kept = this.#kept;
    // Two would be two amounts.
    if (kept.draft?.asked) return;
    // A field that is there only because nobody had said anything yet.
    const isBlank =
      kept.brief === undefined &&
      kept.writing !== undefined &&
      kept.writing.trim() === "";
    const rest = isBlank ? { writing: undefined, isEmpty: true } : {};
    const id = crypto.randomUUID();
    const { thread } = this.#line ?? {};
    const stood = standing({ ...kept, ...rest });
    const { page } = this.#engine;
    const asked: Asked = { id, page, offer, thread, at: Date.now(), stood };
    this.#mine.add(id);
    this.#change({ asked, end: undefined, isLate: undefined }, rest);
    try {
      const { value } = await this.#engine.draft({
        session_id: this.#session,
        ...(thread !== undefined && { thread_id: thread }),
        agent_id: offer.agent_id,
        shown_provider: offer.provider,
        shown_model: offer.model,
        shown_micro_usd: offer.micro_usd,
        shown_on_plan: offer.on_plan,
        shown_credits: offer.credits,
      });
      this.#came(asked, value);
    } catch (error) {
      this.#failed(asked, this.#engine.codeOf(error));
    } finally {
      this.#mine.delete(id);
      this.#set({ isStopping: false });
      void this.look();
    }
  }

  #isAsked({ id }: Asked): boolean {
    return this.#kept.draft?.asked?.id === id;
  }

  #came(asked: Asked, value: HandoffDrafted): void {
    const { agent_id: agent } = asked.offer;
    if (this.#dropped.delete(asked.id)) {
      this.#engine.tell({ is: "dropped", agent, cost: value.cost });
      return;
    }
    // Deleted meanwhile, with what it was for.
    if (!this.#isAsked(asked)) return;
    if (value.outcome === "unfinished") {
      const { why, problem, cost } = value;
      this.#end({
        is: "unfinished",
        agent,
        why,
        problem: problem?.code ?? null,
        cost,
      });
      return;
    }
    const { text, messages, made_from, left_out, marks, taken_off, cost } =
      value;
    const draft = { messages, made_from, left_out, marks, taken_off, cost };
    const { thread } = asked;
    const brief: Brief = {
      text,
      from: { agent, thread, draft },
      isChanged: false,
    };
    const kept = this.#kept;
    if (isInPlace(kept) && !this.#engine.isFixed())
      this.#briefs.change(this.#session, withText(this.#isOver(), brief));
    else {
      const others = kept.draft?.others?.filter((it) => !isUntouched(it)) ?? [];
      this.#change({
        asked: undefined,
        others: [{ brief }, ...others],
        isLate: true,
      });
    }
    if (!this.#engine.isSeen()) this.#engine.tell({ is: "written", agent });
  }

  #isOver(): Kept {
    const kept = this.#kept;
    return { ...kept, draft: { ...kept.draft, asked: undefined } };
  }

  #failed(asked: Asked, code: string): void {
    const { agent_id: agent, provider } = asked.offer;
    if (this.#dropped.delete(asked.id) || !this.#isAsked(asked)) return;
    if (code === "connection_lost") {
      this.#lost = this.#state.running?.id;
      this.#end({ is: "lost", agent });
    }
    // Somebody else was first, and that is on the page in a moment.
    else if (code === "draft_running") this.#change({ asked: undefined });
    else this.#end({ is: "refused", agent, provider, code });
  }

  #end(end: End): void {
    const isStopped = this.#state.isStopping;
    this.#change({ asked: undefined, end });
    if (!this.#engine.isSeen() && !isStopped && end.is !== "closed")
      this.#engine.tell({ is: "unfinished", agent: end.agent });
  }

  // The end of it -------------------------------------------------------------------

  /** Whoever has asked for it is told how it ended. */
  stop(): void {
    this.#set({ isStopping: true });
    const { running } = this.#state;
    // Otherwise the engine has not said yet which one it is, and `heard` goes on.
    if (running) void this.#stopOne(running.id);
  }

  async #stopOne(id: string): Promise<void> {
    try {
      await this.#engine.stop(id);
    } catch {
      this.#set({ isStopping: false });
    }
  }

  /** The engine tells when one begins, and when it is over. */
  heard({ thread_id, running }: HandoffDrafting): void {
    if (thread_id !== (this.#line?.thread ?? null)) return;
    const was = this.#state;
    if (running && was.isStopping) void this.#stopOne(running.id);
    this.#set({
      running: running ?? undefined,
      isStopping: was.isStopping && running !== null,
    });
    // For the one of this window the answer is on its way.
    if (running === null && this.#mine.size === 0) void this.look();
  }

  /** The engine is there again. What it told meanwhile nobody has heard. */
  connected(): void {
    if (this.#lost !== undefined) void this.#stopOne(this.#lost);
    this.#lost = undefined;
    void this.look();
  }

  /** A build has started with the text that was there, so nobody waits for this. */
  drop(): void {
    const { asked } = this.#kept.draft ?? {};
    if (asked === undefined) return;
    if (this.#mine.has(asked.id)) this.#dropped.add(asked.id);
    this.stop();
  }

  /** The window is about to go, and nobody else gets the answer. */
  close(): void {
    const { asked } = this.#kept.draft ?? {};
    if (asked === undefined || !this.#mine.has(asked.id)) return;
    this.stop();
    this.#end({ is: "closed", agent: asked.offer.agent_id });
  }

  // The texts -----------------------------------------------------------------------

  /** Put this one of the others on the page, and what is there in its place. */
  use({ brief }: Other): void {
    this.#briefs.change(this.#session, withText(this.#kept, brief));
  }
}
