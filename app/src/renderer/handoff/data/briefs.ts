// What a session is handed off with, for as long as nothing was started with it:
// the text, where it came from, and which tool was chosen for it.
//
// It is in the same place as the drafts of the chat: see nav/data/unsent-texts.ts. So
// nothing that the user has typed is lost by going back, to another session, by
// loading the page again or by quitting the app, and all windows have the same one. It
// is gone once a build was started with it, and with the message or the session that it
// came from. The engine finds the ids of both in what is kept here.

import type { HandoffTasks } from "@goober/protocol";

/** The message that a text was taken from. */
export interface From {
  message: string;
  /** Undefined for the user's own. */
  agent?: string | undefined;
  /** Undefined in the main line. */
  thread?: string | undefined;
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
}

/** The part of `Storage` that is used. */
export type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

const PREFIX = "goober.brief/";
const NOTHING: Kept = {};

/** Whether something that the user has typed would be lost with it. */
export const isWritten = ({ brief, writing }: Kept): boolean =>
  brief?.isChanged === true ||
  (writing !== undefined && writing !== (brief?.text ?? ""));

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

  /** Its text was deleted for good, and so is every copy of it. */
  forgetMessage(message: string): void {
    for (const [session, { brief, offered }] of [...this.#all]) {
      if (brief?.from?.message === message) this.forget(session);
      else if (offered?.from?.message === message)
        this.change(session, { offered: undefined });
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
