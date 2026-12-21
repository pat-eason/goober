// What the user can do about how Goober looks. Everything shows at once, and the
// engine is asked to keep it.
//
// The way back to the standard look works whatever the screen is like and
// whatever the engine says: with the button, with keys from every screen, and
// from the menu of macOS, which can be read when the window can't.

import type { SettingValues } from "@goober/protocol";
import { explain } from "../nav/data/problems.ts";
import { resetSettings, setSetting } from "../nav/data/workspace.ts";
import { keepFocus, toast } from "../settings/parts/messages.ts";
import { type LookKey, type OwnKey, useAhead } from "./look.tsx";

/** Rejects when the engine does not take it. Then it looks as before. */
export async function choose<K extends LookKey>(
  key: K,
  value: SettingValues[K] & (string | number),
): Promise<void> {
  // Otherwise the rest of what the user has just left would come back with it.
  if (useAhead.getState().standard) await storeStandard();
  await setSetting(key, value);
}

// The user's own colours ------------------------------------------------------------

/** A dragged colour is stored once it stays where it is. */
const SETTLE_MS = 250;
const settling = new Map<OwnKey, ReturnType<typeof setTimeout>>();

/**
 * Show this colour at once. `store` gets it when the user is done with it, and
 * until then nobody else hears of it.
 */
export function tryOwn(
  key: OwnKey,
  color: string,
  store: (color: string) => Promise<unknown>,
): void {
  useAhead.setState(({ own }) => ({ own: { ...own, [key]: color } }));
  clearTimeout(settling.get(key));
  settling.set(
    key,
    setTimeout(async () => {
      settling.delete(key);
      await store(color).catch(() => {});
      // Unless the user has gone on. What is stored shows from now on.
      const { [key]: now, ...rest } = useAhead.getState().own;
      if (now === color) useAhead.setState({ own: rest });
    }, SETTLE_MS),
  );
}

// Back to the standard look -----------------------------------------------------------

let storing: Promise<(() => Promise<void>) | undefined> | undefined;

/** One at a time: a second request finds the first one under way. */
function storeStandard() {
  storing ??= resetSettings("look")
    .then((undo) => {
      useAhead.setState({ standard: false });
      return undo;
    })
    .finally(() => {
      storing = undefined;
    });
  return storing;
}

/**
 * Never fails: when the engine can't store it, the app looks like this all the
 * same, and it is stored as soon as there is a connection.
 */
export async function backToStandard(): Promise<void> {
  for (const timer of settling.values()) clearTimeout(timer);
  settling.clear();
  useAhead.setState({ standard: true, own: {} });
  // The user's own colours are hidden now, and one of them may have had it.
  keepFocus();
  if (storing !== undefined) return;
  try {
    const undo = await storeStandard();
    toast({ text: "The standard look is back.", ...(undo && { undo }) });
  } catch (error) {
    toast({
      text: `The standard look is back, but Goober couldn't store it yet. ${explain(error)}`,
    });
  }
}

/** Option, Command and 0. Command and 0 is for the size of the page. */
const isForStandard = (event: KeyboardEvent): boolean =>
  event.code === "Digit0" &&
  event.altKey &&
  event.metaKey &&
  !event.ctrlKey &&
  !event.shiftKey;

/** Called once, when the page begins. */
export function listenForStandard(): void {
  window.addEventListener(
    "keydown",
    (event) => {
      if (!isForStandard(event)) return;
      // The menu has the same keys, and gets what the page does not take.
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!event.repeat) void backToStandard();
    },
    { capture: true },
  );
  window.goober.onStandardLook(() => void backToStandard());
  window.goober.onStatus(({ state }) => {
    if (state === "connected" && useAhead.getState().standard)
      void backToStandard();
  });
}
