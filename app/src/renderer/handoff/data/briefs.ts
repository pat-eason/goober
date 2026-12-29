// What a session is handed off with, for as long as nothing was started with it:
// the text, where it came from, and which tool was chosen for it.
//
// It is in the same place as the drafts of the chat: see nav/data/unsent-texts.ts. So
// nothing that the user has typed is lost by going back, to another session, by
// loading the page again or by quitting the app, and all windows have the same one. It
// is gone once a build was started with it, and with the message or the session that it
// came from. The engine finds the ids of both in what is kept here. What was sent to a
// tool that is at work stays until that has it, because it can still come back.

import type { HandoffTasks } from "@goober/protocol";
import type { Drafting, WrittenFrom } from "./draft.ts";

/** What a text was taken from. */
export interface From {
  /** The message. Undefined for one that was written from all of them. */
  message?: string | undefined;
  /** Undefined for the user's own. */
  agent?: string | undefined;
  /** Undefined in the main line. */
  thread?: string | undefined;
  /**
   * That agent wrote it from the whole conversation. It stays with the text when the
   * user changes that, because what the agent had read can still be in it.
   */
  draft?: WrittenFrom | undefined;
}

export interface Brief {
  text: string;
  /** Undefined for one that the user began themselves. */
  from?: From | undefined;
  /** The user has changed it since, so nothing else may take its place. */
  isChanged: boolean;
}

export interface Kept {
  brief?: Brief | undefined;
  /**
   * This plan document goes along in the place of `brief`, by its id. Only a click of
   * the user on that very document writes it here, and `brief` is there again once
   * they leave the document out.
   */
  document?: string | undefined;
  /** Where the user wants to take it from. Undefined for the conversation. */
  source?: string | undefined;
  /**
   * The user pressed "Hand off" on this message, and there was a text of their
   * own already. Which of the two it is to be is for them to say.
   */
  offered?: Brief | undefined;
  /** What the field has in it while the user writes, until they are done. */
  writing?: string | undefined;
  /** Only when the user has chosen one here. */
  tool?: string | undefined;
  /** What the user has said about the open tasks of the plan. */
  tasks?: HandoffTasks | undefined;
  /** Another tool was chosen after they had confirmed the tasks for this one. */
  confirmedFor?: string | undefined;
  /** The tasks are all that there is to say, so there is no text. */
  isEmpty?: boolean | undefined;
  /** How far an agent is that writes the text, and what isn't on the page for it. */
  draft?: Drafting | undefined;
  /**
   * It was sent with this, by its id, and waits for a tool that was at work. When that
   * comes back it is still here, and says that the user has to hear of it.
   */
  waits?: string | undefined;
}

/** The part of `Storage` that is used. */
export type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

const PREFIX = "goober.brief/";
const NOTHING: Kept = {};

/** Whether something that the user has typed or paid for would be lost with it. */
export const isWritten = ({ brief, writing }: Kept): boolean =>
  brief?.isChanged === true ||
  brief?.from?.draft !== undefined ||
  (writing !== undefined && writing !== (brief?.text ?? ""));

/** What there is once the user is done with the field, and with nothing else. */
export function doneWriting({ brief, writing, draft }: Kept): Partial<Kept> {
  if (writing === undefined || writing === brief?.text)
    return { writing: undefined };
  const rest = {
    writing: undefined,
    // Why there was no text from an agent has been read by then.
    ...(draft?.end && { draft: { ...draft, end: undefined } }),
  };
  // Only the background of tasks can be nothing.
  if (writing.trim() === "")
    return { ...rest, brief: undefined, isEmpty: true };
  return {
    ...rest,
    brief: { ...brief, text: writing, isChanged: true },
    isEmpty: undefined,
  };
}

export class Briefs {
  readonly #shelf: Shelf;
  readonly #listeners = new Set<() => void>();
  /** By session, as objects that stay the same until something changes. */
  readonly #all = new Map<string, Kept>();

  constructor(shelf: Shelf) {
    this.#shelf = shelf;
    this.#readAll();
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  readonly of = (session: string): Kept => this.#all.get(session) ?? NOTHING;

  change(session: string, change: Partial<Kept>): void {
    const next: Kept = { ...this.of(session), ...change };
    this.#all.set(session, next);
    this.#shelf.setItem(PREFIX + session, JSON.stringify(next));
    this.#tell();
  }

  forget(session: string): void {
    if (!this.#all.delete(session)) return;
    this.#shelf.removeItem(PREFIX + session);
    this.#tell();
  }

  /** The sessions whose text was sent and may still wait, each with what it went with. */
  waiting(): (readonly [session: string, send: string])[] {
    return [...this.#all].flatMap(([session, { waits }]) =>
      waits === undefined ? [] : [[session, waits] as const],
    );
  }

  /** The tool has what waited. A text that came meanwhile is for the next one. */
  hasGone(session: string): void {
    const { offered: brief } = this.of(session);
    this.forget(session);
    if (brief) this.change(session, { brief });
  }

  /** It was deleted for good. No word of it was here, only which one it was. */
  forgetDocument(document: string): void {
    for (const [session, kept] of [...this.#all])
      if (kept.document === document)
        this.change(session, { document: undefined });
  }

  /**
   * Its text was deleted for good, and so is every copy of it. What an agent wrote
   * can repeat each message that it was made from. The engine has deleted its copy of
   * all that is kept here by then, and gets what is left.
   */
  forgetMessage(message: string): void {
    const isGone = (it: Brief | undefined) =>
      it?.from?.message === message ||
      it?.from?.draft?.made_from.includes(message) === true;
    for (const [session, { brief, offered, draft }] of [...this.#all]) {
      const others = draft?.others?.filter((it) => !isGone(it.brief));
      const [first, ...rest] = others ?? [];
      const isWithout = others?.length !== draft?.others?.length;
      if (isGone(brief)) {
        // What the user had written themselves before is still theirs.
        if (first?.brief)
          this.change(session, { brief: first.brief, draft: { others: rest } });
        else this.forget(session);
      } else if (isWithout)
        this.change(session, {
          draft: { ...draft, others, isLate: undefined },
        });
      if (isGone(offered)) this.change(session, { offered: undefined });
    }
  }

  /** Another page has changed what is under `key`, or all of it. */
  readonly changed = (key: string | null): void => {
    if (key !== null && !key.startsWith(PREFIX)) return;
    this.#readAll();
    this.#tell();
  };

  #readAll(): void {
    this.#all.clear();
    for (let at = 0; at < this.#shelf.length; at += 1) {
      const key = this.#shelf.key(at);
      if (!key?.startsWith(PREFIX)) continue;
      const text = this.#shelf.getItem(key);
      if (text !== null)
        this.#all.set(key.slice(PREFIX.length), JSON.parse(text) as Kept);
    }
  }

  #tell(): void {
    for (const listener of [...this.#listeners]) listener();
  }
}
