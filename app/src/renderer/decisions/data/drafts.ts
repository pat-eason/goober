// The questions that the user is writing: a new one for each plan, and other
// words for one that is there. They are for as long as the window is there, so
// going to another tab and back loses nothing.

import type { Decision } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { written } from "../../identifiers/names.tsx";
import type { Plan } from "./decisions.ts";

export interface Words {
  question: string;
  answers: readonly string[];
}

export interface Draft {
  words: Words;
  /** In whose plan it is being written. */
  plan: Plan;
  /** What it said when the user began. Undefined for a new one. */
  from?: { number: number; revision: number; words: Words };
}

/** A question has two answers at least, so there is a field for each of them. */
const BLANK: Words = { question: "", answers: ["", ""] };

/** Under which name the new one of a plan is kept. The others have their id. */
export const newIn = (plan: Plan): string => `new/${plan ?? "none"}`;

export const wordsOf = ({ question, answers }: Decision): Words => ({
  question: written(question),
  answers: answers.map(({ text }) => written(text)),
});

/** As they are sent. A field with nothing in it is no answer. */
export const toSend = ({ question, answers }: Words) => ({
  question: question.trim(),
  answers: answers.map((answer) => answer.trim()).filter(Boolean),
});

const isSame = (a: Words, b: Words): boolean =>
  JSON.stringify(toSend(a)) === JSON.stringify(toSend(b));

/** Whether something would be lost with it. */
export const isChanged = ({ words, from }: Draft): boolean =>
  !isSame(words, from?.words ?? BLANK);

let drafts: ReadonlyMap<string, Draft> = new Map();
const listeners = new Set<() => void>();

export function watch(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

export const allDrafts = (): ReadonlyMap<string, Draft> => drafts;

/** Undefined takes it away. */
export function keepDraft(id: string, draft: Draft | undefined): void {
  const next = new Map(drafts);
  if (draft === undefined) next.delete(id);
  else next.set(id, draft);
  drafts = next;
  for (const listener of [...listeners]) listener();
}

export const useDrafts = (): ReadonlyMap<string, Draft> =>
  useSyncExternalStore(watch, allDrafts);

/** What has been written already stays. */
export function beginNew(plan: Plan): void {
  const id = newIn(plan);
  if (!drafts.has(id)) keepDraft(id, { words: BLANK, plan });
}

export function beginEdit(decision: Decision): void {
  const { id, number, revision, plan_session_id: plan } = decision;
  if (drafts.has(id)) return;
  const words = wordsOf(decision);
  keepDraft(id, { words, plan, from: { number, revision, words } });
}

/** Whether something in the plan of this session is not saved. */
export const hasUnsaved = (plan: Plan): boolean =>
  [...drafts.values()].some((draft) => draft.plan === plan && isChanged(draft));
