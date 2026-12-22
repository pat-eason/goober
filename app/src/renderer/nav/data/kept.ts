// What somebody has typed into a form that makes something, for when they go and
// get something else first and come back. It is in memory only and never stored.

import { useState } from "react";

const all = new Map<string, unknown>();

/** Like `useState`, but it is as it was when the screen opens again. */
export function useKept<T extends object>(
  name: string,
  start: T,
): [T, (change: Partial<T>) => void] {
  const [now, setNow] = useState<T>(() => (all.get(name) as T) ?? start);
  return [
    now,
    (change) => {
      // Two changes can come before the screen is drawn again.
      const next = { ...((all.get(name) as T) ?? now), ...change };
      all.set(name, next);
      setNow(next);
    },
  ];
}

/** Once it is made, or the user wants none of it. */
export const forgetKept = (name: string): void => {
  all.delete(name);
};
