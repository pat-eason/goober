// The line of a file that somebody wants to see, from when they said so until its
// text is on display. By the id of the file, and for one of its two views.

import type { FileView } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { LineAt } from "./picked.ts";

const lines = new Map<string, { view: FileView; line: LineAt }>();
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

/** A number is one of the file as it is now. */
export function wantLine(
  ref: string,
  line: number | LineAt,
  view: FileView = "whole",
): void {
  const at = typeof line === "number" ? { side: "new", number: line } : line;
  lines.set(ref, { view, line: at as LineAt });
  tell();
}

export function sawLine(ref: string): void {
  if (lines.delete(ref)) tell();
}

export const useWantedLine = (
  ref: string,
  view: FileView,
): LineAt | undefined => {
  const now = () => {
    const wanted = lines.get(ref);
    return wanted?.view === view ? wanted.line : undefined;
  };
  return useSyncExternalStore(watch, now, now);
};
