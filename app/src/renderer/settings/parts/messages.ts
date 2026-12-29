// What the app has to say: one message for everybody, with Undo where there is
// one, and words for a screen reader only. toast.tsx shows them.

import { useSyncExternalStore } from "react";

export interface MessageLink {
  label: string;
  href: string;
  /** Done before it goes there, for a place that can show one of several things. */
  go?: () => void;
}

interface Message {
  text: string;
  undo?: () => Promise<unknown>;
  /** Where to go on, for those who want to. */
  link?: MessageLink;
}

/** Each has a number, so that the same words again are something new. */
interface State {
  shown?: (Message & { number: number }) | undefined;
  said?: { text: string; number: number };
}

let state: State = {};
let last = 0;
const listeners = new Set<() => void>();

function set(next: State): void {
  state = next;
  for (const listener of listeners) listener();
}

/** Say something to a screen reader that everybody else can see already. */
export const announce = (text: string): void =>
  set({ ...state, said: { text, number: ++last } });

/**
 * Replaces the one before. What comes back takes this one away again, for when
 * it is no longer true, and leaves any other that has come since. It says whether
 * this one was still there.
 */
export function toast(message: Message): () => boolean {
  const number = ++last;
  set({ ...state, shown: { ...message, number } });
  const { text, undo } = message;
  announce(undo ? `${text} You can undo this.` : text);
  return () => {
    const isThere = state.shown?.number === number;
    if (isThere) dismiss();
    return isThere;
  };
}

export const dismiss = (): void => set({ ...state, shown: undefined });

/** For when something is deleted for good, which a message can still name. */
export const forgetMessages = (): void => set({});

export function useMessages(): State {
  const read = () => state;
  return useSyncExternalStore(watch, read, read);
}

function watch(changed: () => void): () => void {
  listeners.add(changed);
  return () => listeners.delete(changed);
}

/**
 * Take the keyboard to something in a screen that has just opened. The frame
 * around it gives the focus to the screen, and this comes after that. The inner
 * parts of a screen ask first, so an outer one can look whether the focus is
 * `taken`.
 */
export function focusAfterOpening(
  element: HTMLElement | null | undefined,
  taken: () => boolean = () => false,
): void {
  queueMicrotask(() => {
    if (!taken()) element?.focus();
  });
}

/**
 * When what had the focus is gone, go on at the top of the screen. Call it once
 * the page has been drawn again.
 */
export function keepFocus(): void {
  requestAnimationFrame(() => {
    const { activeElement } = document;
    if (activeElement === null || activeElement === document.body)
      document.querySelector<HTMLElement>("main")?.focus();
  });
}
