// Terminals that rang their bell while the user was looking elsewhere. A
// program can ring thousands of times in a second, so this is a set and not a
// list of events.

import { create } from "zustand";

/** Ids of terminals. Subscribe to it to hear of a bell outside of the tabs. */
export const useAttention = create<ReadonlySet<string>>()(() => new Set());

export function wantsAttention(terminal: string): void {
  const now = useAttention.getState();
  if (!now.has(terminal))
    useAttention.setState(new Set([...now, terminal]), true);
}

/** The user has turned to it, or it is gone. */
export function clearAttention(terminal: string): void {
  const now = useAttention.getState();
  if (!now.has(terminal)) return;
  const left = new Set(now);
  left.delete(terminal);
  useAttention.setState(left, true);
}
