// No event tells when a key comes or goes. Whoever changes one in this window
// says so here, and whatever depends on that asks again.

import { useEffect } from "react";

const asking = new Set<() => void>();

export const keysChanged = (): void => {
  for (const again of asking) again();
};

/** Also when the window is back in front: the Keychain can change outside. */
export function useKeyChanges(again: () => void): void {
  useEffect(() => {
    asking.add(again);
    window.addEventListener("focus", again);
    return () => {
      asking.delete(again);
      window.removeEventListener("focus", again);
    };
  }, [again]);
}
