// The line of a file that somebody wants to see, from when they said so until its
// text is on display. By the id of the file.

import { useSyncExternalStore } from "react";

const lines = new Map<string, number>();
const listeners = new Set<() => void>();
const tell = () => {
  for (const listener of [...listeners]) listener();
};
const watch = (changed: () => void) => {
  listeners.add(changed);
  return () => {
    listeners.delete(changed);
  };
};

export function wantLine(ref: string, line: number): void {
  lines.set(ref, line);
  tell();
}

export function sawLine(ref: string): void {
  if (lines.delete(ref)) tell();
}

export const useWantedLine = (ref: string): number | undefined => {
  const now = () => lines.get(ref);
  return useSyncExternalStore(watch, now, now);
};
