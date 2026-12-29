// Where the keyboard is, and what its keys do in the work area.

import { useEffect, useRef, useState } from "react";
import { type Action, actionOf, KEYS } from "./keys.ts";

/** A text field where the arrows with Command move the cursor. */
export const isTextField = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement &&
  target.matches("input, textarea, [contenteditable]") &&
  target.closest(".terminal-pane") === null;

/** Something is in front that the user has to answer or close first. */
const isAsking = (): boolean =>
  document.querySelector("dialog[open], .work-popover:popover-open") !== null;

/** Everybody who listens for a key now. */
const listening = new Set<(action: Action) => (() => void) | undefined>();

/**
 * What a key does on this screen, for a way there that isn't a key: see
 * chat/skills/commands.tsx. Undefined while nobody listens for it.
 */
export function wayTo(action: Action): (() => void) | undefined {
  for (const find of listening) {
    const run = find(action);
    if (run) return run;
  }
  return undefined;
}

/**
 * They work wherever the keyboard is, and not while something else is asked.
 * Several can listen, each for keys of its own.
 */
export function useKeys(
  act: Readonly<Partial<Record<Action, () => void>>>,
  hasTab: boolean,
): void {
  const now = useRef({ act, hasTab });
  now.current = { act, hasTab };
  // The menu bar has some of them too. A key comes here first, and then it isn't
  // for the menu any more, so this is for whoever clicks there.
  useEffect(
    () =>
      window.goober.onMenu((choice) => {
        if (choice in KEYS && !isAsking())
          now.current.act[choice as Action]?.();
      }),
    [],
  );
  useEffect(() => {
    const find = (action: Action) => now.current.act[action];
    listening.add(find);
    return () => void listening.delete(find);
  }, []);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const action = actionOf(event);
      if (action === undefined || event.defaultPrevented) return;
      const run = now.current.act[action];
      if (run === undefined) return;
      const { isForText, repeats } = KEYS[action];
      if (isForText && isTextField(event.target)) return;
      const asks = isAsking();
      // With nothing to close here it is for the window.
      if (action === "close_tab" && !now.current.hasTab && !asks) return;
      event.preventDefault();
      if (asks || (event.repeat && !repeats)) return;
      run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** Long enough that nobody sees it who only presses Command with another key. */
const HELD_MS = 500;

/** Whether Command is held down alone, as by somebody who looks for its keys. */
export function useHeldCommand(): boolean {
  const [isHeld, setHeld] = useState(false);
  useEffect(() => {
    let timer: number | undefined;
    const end = () => {
      window.clearTimeout(timer);
      setHeld(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.repeat && event.key === "Meta") return;
      end();
      const isAlone = !event.shiftKey && !event.altKey && !event.ctrlKey;
      if (event.key === "Meta" && isAlone && !isAsking())
        timer = window.setTimeout(() => setHeld(true), HELD_MS);
    };
    // First of all, because a terminal keeps some of them for itself. The window
    // doesn't hear that Command is let go once another app is in front.
    const first = { capture: true };
    window.addEventListener("keydown", onKey, first);
    window.addEventListener("keyup", end, first);
    window.addEventListener("pointerdown", end, first);
    window.addEventListener("blur", end);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("keydown", onKey, first);
      window.removeEventListener("keyup", end, first);
      window.removeEventListener("pointerdown", end, first);
      window.removeEventListener("blur", end);
    };
  }, []);
  return isHeld;
}

/**
 * What has the keyboard can be gone from one moment to the next, when a tab is
 * moved here or another window shows another one. Then it goes to the `rest`,
 * and never into another terminal, where somebody would type on.
 *
 * `turned` is another one when the user has just gone somewhere.
 */
export function useKeptFocus(turned: unknown, rest: () => void) {
  const last = useRef<HTMLElement>(undefined);
  const before = useRef(turned);
  // After every change, because any of them can take it away.
  useEffect(() => {
    const isTurning = before.current !== turned;
    before.current = turned;
    const it = last.current;
    if (it === undefined || it.checkVisibility()) return;
    last.current = undefined;
    // A field for a name says itself where the keyboard goes after it.
    if (isTurning || it.matches(".tab-field")) return;
    // What is in the tab may know better where it goes, and says so by then.
    queueMicrotask(() => {
      const { activeElement } = document;
      if (activeElement === document.body || activeElement === it) rest();
    });
  });
  return {
    onFocus: ({ target }: { target: EventTarget }) => {
      last.current = target as HTMLElement;
    },
    onBlur: ({ target }: { target: EventTarget }) => {
      // The user went somewhere else.
      if ((target as HTMLElement).checkVisibility()) last.current = undefined;
    },
  };
}
