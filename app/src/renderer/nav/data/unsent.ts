// The one place for what the user is still writing. See unsent-texts.ts.

import { call, EngineError } from "../../shell/engine.ts";
import { UnsentTexts } from "./unsent-texts.ts";

const LOST: readonly string[] = ["not_connected", "connection_lost"];
const isLost = (error: unknown): boolean =>
  error instanceof EngineError && LOST.includes(error.code);

/**
 * Used like `localStorage`. Nothing else in the page keeps a text there: the guide
 * has a word of its own in it, which says that somebody was there before.
 */
export const unsent = new UnsentTexts(() => localStorage, {
  list: async () => (await call("unsent.list", {})).items,
  keep: (name, text) => call("unsent.keep", { name, text }),
  isLost,
});

let hasBegun = false;
function begin(): void {
  if (hasBegun) return;
  hasBegun = true;
  window.addEventListener("pagehide", () => unsent.tellAtOnce());
  window.goober.onStatus(({ state }) => {
    if (state === "connected") void unsent.tell();
  });
}

/**
 * Called before anything is drawn that shows such a text. Rejects when the engine
 * went away meanwhile, and is called again then. Any other reason is no reason to
 * keep the user out.
 */
export async function bringBack(): Promise<void> {
  begin();
  try {
    if (!(await unsent.bringBack())) return;
  } catch (error) {
    if (isLost(error)) throw error;
    return;
  }
  // As if another window had written all of it. Everybody listens to that already.
  window.dispatchEvent(new StorageEvent("storage", { key: null }));
}
