// No event tells when a key comes or goes. Whoever changes one in this window
// says so here, and whatever depends on that asks again.

import { useCallback, useEffect, useState } from "react";
import { LITELLM } from "../../settings/providers.ts";
import { call } from "../../shell/engine.ts";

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

/** Asked without reading it. LiteLLM can also need none. */
async function hasKey(provider: string): Promise<boolean> {
  if (provider !== LITELLM)
    return (await call("secrets.exists", { provider })).exists;
  const { place, key } = await call("litellm.get", {});
  return place !== null && key !== "missing";
}

/** Whether there is a key by now. False until that is known. */
export function useHasKey(provider: string | undefined): boolean {
  const [found, setFound] = useState(false);
  const ask = useCallback(() => {
    if (provider === undefined) setFound(false);
    // Without an answer it stays as it was. The engine looks before it sends.
    else hasKey(provider).then(setFound, () => {});
  }, [provider]);
  useEffect(ask, [ask]);
  useKeyChanges(ask);
  return found;
}
