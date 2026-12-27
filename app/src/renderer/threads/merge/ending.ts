// How a thread is about to end: what the user was shown, and what they have
// written. Nothing ends here without `confirm`.
//
// - What the user was shown has a number, and the engine ends nothing if
//   something has changed since. Then there is a new look, which says what is
//   different, and it takes another yes.
// - What the user has written stays through all of that. A text that an agent
//   wrote before the change is asked about: it can miss something, or repeat
//   what was deleted.
// - It is kept like a draft in the chat, in the memory of the app and in no file.
//   It goes when the thread has ended, when the text of the session is deleted,
//   and when the app quits.

import type {
  ConfirmHow,
  DraftKind,
  Event,
  MergeDraft,
  Merged,
  MergeMode,
  MergePreview,
  ProviderProblem,
  Versioned,
} from "@goober/protocol";

/** What it asks of the engine, for one thread. */
export interface Source {
  preview(): Promise<Versioned<MergePreview>>;
  draft(
    kind: DraftKind,
    shown_micro_usd: number | null,
    shown_on_plan: boolean,
  ): Promise<Versioned<MergeDraft>>;
  confirm(seq: number, how: ConfirmHow): Promise<Versioned<Merged>>;
  codeOf(error: unknown): string | undefined;
}

/** A recap or a note, for as long as it is being written. */
export interface Written {
  text: string;
  /** An agent wrote it, and the user may have changed it since. */
  draft?: {
    id: string;
    agent: string;
    /** The thread has changed since it was written. */
    isOld?: boolean;
    /** It broke off. */
    problem?: ProviderProblem | null;
    isWhole: boolean;
  };
  /** What was there before an agent wrote this, to get it back. */
  before?: string;
}

/** What is kept when the window is closed. */
export interface Kept {
  mode: MergeMode;
  recap: Written;
  handoff: Written;
  title: string;
}

export interface Look {
  seq: number;
  preview: MergePreview;
}

export interface State extends Kept {
  /** What the user was shown. Undefined until the first one is there. */
  look?: Look;
  /** The one before, if it was not the same. */
  last?: Look;
  /** Something has changed since, so it is time for another one. */
  isOutdated: boolean;
  /** Something was said or deleted in the thread since `last`. */
  isTouched: boolean;
  /** The price in the last look was not the right one any more. */
  isDearer: boolean;
  isLooking: boolean;
  drafting?: DraftKind;
  isEnding: boolean;
  /** The last thing that failed. */
  error?: unknown;
}

const NEW: Kept = {
  mode: "recap",
  recap: { text: "" },
  handoff: { text: "" },
  title: "",
};

/** What the engine answers when the user was shown something else. */
const CHANGED = [
  "merge_stale",
  "merge_target_changed",
  "merge_target_busy",
  "thread_busy",
];

export class Ending {
  readonly #thread: string;
  readonly #source: Source;
  readonly #keep: (kept: Kept) => void;
  readonly #listeners = new Set<() => void>();
  #state: State;
  #lookAgain = false;

  constructor(
    thread: string,
    source: Source,
    kept: Kept | undefined,
    keep: (kept: Kept) => void,
  ) {
    this.#thread = thread;
    this.#source = source;
    this.#keep = keep;
    this.#state = {
      ...(kept ?? NEW),
      isOutdated: false,
      isTouched: false,
      isDearer: false,
      isLooking: false,
      isEnding: false,
    };
  }

  // Both are handed to React as they are.
  readonly state = (): State => this.#state;
  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  #set(change: Partial<State>): void {
    this.#state = { ...this.#state, ...change };
    const { mode, recap, handoff, title } = this.#state;
    this.#keep({ mode, recap, handoff, title });
    for (const listener of [...this.#listeners]) listener();
  }

  // Writing ---------------------------------------------------------------------

  choose(mode: MergeMode): void {
    this.#set({ mode, error: undefined });
  }

  call(title: string): void {
    this.#set({ title });
  }

  write(kind: DraftKind, text: string): void {
    const { draft } = this.#state[kind];
    // With nothing left of the draft it is the user's own.
    this.#set({
      [kind]: text.trim() === "" || !draft ? { text } : { text, draft },
    });
  }

  /** The user has read an old draft again, and takes it for their own. */
  adopt(kind: DraftKind): void {
    this.#set({ [kind]: { text: this.#state[kind].text } });
  }

  /** Back to what was there before an agent wrote. */
  restore(kind: DraftKind): void {
    this.#set({ [kind]: { text: this.#state[kind].before ?? "" } });
  }

  // Looking ---------------------------------------------------------------------

  /** Ask what ending the thread now would do, and show that from now on. */
  async look(): Promise<void> {
    if (this.#state.isLooking) {
      this.#lookAgain = true;
      return;
    }
    this.#set({ isLooking: true });
    try {
      do {
        this.#lookAgain = false;
        const { seq, value } = await this.#source.preview();
        const { look, last, isOutdated } = this.#state;
        this.#set({
          look: { seq, preview: value },
          last: isOutdated ? look : last,
          isOutdated: false,
          error: undefined,
        });
      } while (this.#lookAgain);
    } catch (error) {
      this.#set({ error });
    } finally {
      this.#set({ isLooking: false });
    }
  }

  /** It is opened again: what there is to say about the last time is said. */
  open(): void {
    this.#set({
      last: undefined,
      isTouched: false,
      isDearer: false,
      error: undefined,
    });
    void this.look();
  }

  /** An event about the session of this thread. */
  receive({ seq, kind, entity_type, entity_id, data }: Event): void {
    const { look } = this.#state;
    if (!look || seq <= look.seq || kind === "message.part_saved") return;
    const { preview } = look;
    const isHere = data.thread_id === this.#thread;
    const isThere = data.thread_id === (preview.into?.id ?? null);
    if (entity_type === "burst" && (isHere || isThere) && preview.busy) {
      // Nothing can be confirmed until this is over, so nobody is misled.
      this.#change(isHere);
      void this.look();
    } else if (isHere && ["message", "burst"].includes(entity_type)) {
      this.#change(true);
    } else if (entity_type === "thread" && entity_id !== this.#thread) {
      // It can be where this goes, or one that would stay behind.
      const ends = /^thread\.(merged|handed_off|discarded|restored)$/;
      const isBelow = data.parent_thread_id === this.#thread;
      if (ends.test(kind) || isBelow) this.#change(false);
    }
  }

  /** `inside` says that something in the thread itself is different. */
  #change(inside: boolean): void {
    const old = (written: Written): Written =>
      inside && written.draft
        ? { ...written, draft: { ...written.draft, isOld: true } }
        : written;
    const { recap, handoff, isOutdated, isTouched } = this.#state;
    this.#set({
      isOutdated: true,
      isTouched: inside || (isOutdated && isTouched),
      recap: old(recap),
      handoff: old(handoff),
    });
  }

  // Doing -----------------------------------------------------------------------

  /** Let an agent write it. What was there can be had back. */
  async draft(kind: DraftKind): Promise<void> {
    const { look, drafting } = this.#state;
    if (!look?.preview.draft || drafting) return;
    const { [`${kind}_micro_usd` as const]: price, on_plan } =
      look.preview.draft;
    this.#set({ drafting: kind, isDearer: false, error: undefined });
    try {
      const { value } = await this.#source.draft(kind, price, on_plan);
      const { text, before } = this.#state[kind];
      const { draft_id: id, agent_id: agent, complete, problem } = value;
      const mine = this.#state[kind].draft ? before : text;
      if (value.text === "") this.#set({ error: problem ?? undefined });
      else
        this.#set({
          [kind]: {
            text: value.text,
            draft: { id, agent, isWhole: complete, problem },
            ...(mine?.trim() ? { before: mine } : {}),
          },
        });
    } catch (error) {
      if (this.#source.codeOf(error) === "price_changed") {
        this.#set({ isDearer: true });
        await this.look();
      } else {
        this.#set({ error });
      }
    } finally {
      const { drafting: _, ...rest } = this.#state;
      this.#state = rest;
      this.#set({});
    }
  }

  /**
   * End it, as it was shown. Undefined when that was not to be, and then the
   * state says why.
   */
  async confirm(): Promise<Versioned<Merged> | undefined> {
    const { look, isOutdated, isEnding, mode, recap, handoff, title } =
      this.#state;
    if (!look || isOutdated || isEnding || look.preview.busy) return undefined;
    const into_thread_id = look.preview.into?.id ?? null;
    const of = ({ text, draft }: Written) => ({
      text,
      draft_id: draft?.id ?? null,
    });
    const how: ConfirmHow =
      mode === "full"
        ? { mode, into_thread_id }
        : mode === "recap"
          ? { mode, into_thread_id, ...of(recap) }
          : { mode, ...of(handoff), title: title.trim() || null };
    this.#set({ isEnding: true, error: undefined });
    try {
      return await this.#source.confirm(look.seq, how);
    } catch (error) {
      const code = this.#source.codeOf(error) ?? "";
      if (CHANGED.includes(code)) {
        this.#change(code === "merge_stale");
        await this.look();
      } else {
        this.#set({ error });
      }
      return undefined;
    } finally {
      this.#set({ isEnding: false });
    }
  }
}
