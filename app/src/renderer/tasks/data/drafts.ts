// What the user is writing in tasks and has not saved: one draft for each task or
// suggestion, and one for a new task in each plan.
//
// It is in the same place as the drafts of the chat, which is the memory of the
// app and no file: see chat/data/outbox.ts. So it survives going to another tab
// or session, a page that is loaded again, and a tab that is closed. A draft
// knows which text it was begun with, so nobody's change is written over without
// the user having seen it.

import type { Plan } from "./lists.ts";

export interface Words {
  title: string;
  details: string;
  doneWhen: string;
}

export interface Draft {
  words: Words;
  /** In whose plan it is being written. */
  plan: Plan;
  /** What it said when the user began. Undefined for a new task. */
  from?: { number: number; revision: number; words: Words } | undefined;
  /** Of a new task, whether there is more to it than a title. */
  isLong?: boolean | undefined;
}

export type Drafted = ReadonlyMap<string, Draft>;

/** The part of `Storage` that is used. */
export type Shelf = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

const PREFIX = "goober.task/";
const NONE: Drafted = new Map();

export const BLANK: Words = { title: "", details: "", doneWhen: "" };

/** Under which name the new task of a plan is kept. The others have their id. */
export const newIn = (plan: Plan): string => `new/${plan ?? "none"}`;

export const isSame = (a: Words, b: Words): boolean =>
  a.title === b.title && a.details === b.details && a.doneWhen === b.doneWhen;

/** Whether something would be lost with it. */
export const isChanged = ({ words, from }: Draft): boolean =>
  from === undefined
    ? Object.values(words).some((text) => text.trim() !== "")
    : !isSame(words, from.words);

export class Drafts {
  readonly #shelf: Shelf;
  readonly #listeners = new Set<() => void>();
  /** By project, as maps that stay the same until something changes. */
  readonly #all = new Map<string, Drafted>();

  constructor(shelf: Shelf) {
    this.#shelf = shelf;
    this.#readAll();
  }

  readonly watch = (changed: () => void): (() => void) => {
    this.#listeners.add(changed);
    return () => this.#listeners.delete(changed);
  };

  /** All of a project, by task. */
  readonly of = (project: string): Drafted => this.#all.get(project) ?? NONE;

  write(project: string, id: string, draft: Draft): void {
    this.#shelf.setItem(keyOf(project, id), JSON.stringify(draft));
    this.#set(project, id, draft);
    this.#tell();
  }

  forget(project: string, id: string): void {
    if (!this.of(project).has(id)) return;
    this.#shelf.removeItem(keyOf(project, id));
    this.#set(project, id, undefined);
    this.#tell();
  }

  /** The user has moved the task, and goes on writing where it is now. */
  follow(project: string, id: string, plan: Plan): void {
    const draft = this.of(project).get(id);
    if (draft && draft.plan !== plan)
      this.write(project, id, { ...draft, plan });
  }

  /** Its text is to be gone, or what it is about. */
  forgetWhere(isGone: (id: string, draft: Draft, project: string) => boolean) {
    for (const [project, drafts] of [...this.#all])
      for (const [id, draft] of drafts)
        if (isGone(id, draft, project)) this.forget(project, id);
  }

  /** Whether something in the plan of this session is not saved. */
  hasUnsaved(plan: Plan): boolean {
    for (const drafts of this.#all.values())
      for (const draft of drafts.values())
        if (draft.plan === plan && isChanged(draft)) return true;
    return false;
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
      if (text === null) continue;
      const [project = "", ...id] = key.slice(PREFIX.length).split("/");
      this.#set(project, id.join("/"), JSON.parse(text) as Draft);
    }
  }

  #set(project: string, id: string, draft: Draft | undefined): void {
    const all = new Map(this.of(project));
    if (draft === undefined) all.delete(id);
    else all.set(id, draft);
    this.#all.set(project, all);
  }

  #tell(): void {
    for (const listener of [...this.#listeners]) listener();
  }
}

const keyOf = (project: string, id: string) => `${PREFIX}${project}/${id}`;
