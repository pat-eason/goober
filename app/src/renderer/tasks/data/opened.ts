// What is opened in this window: tasks, decisions, and the parts of a plan that are
// over. A part has a name of its own.

import { useSyncExternalStore } from "react";

/** Of this window, and for as long as it is there. */
let opened: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

const watchOpened = (changed: () => void): (() => void) => {
  listeners.add(changed);
  return () => listeners.delete(changed);
};

export function setOpened(what: string, isOpen: boolean): void {
  if (opened.has(what) === isOpen) return;
  const now = new Set(opened);
  if (isOpen) now.add(what);
  else now.delete(what);
  opened = now;
  for (const listener of [...listeners]) listener();
}

/** Whether this is opened, by a name of its own. A task has its id. */
export const useOpened = (what: string): boolean =>
  useSyncExternalStore(watchOpened, () => opened.has(what));
