// Where the keyboard is, and what its keys do in the work area.

import { useEffect, useRef } from "react";
import { type Action, actionOf, KEYS } from "./keys.ts";

/** A text field where the arrows with Command move the cursor. */
export const isTextField = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement &&
  target.matches("input, textarea, [contenteditable]") &&
  target.closest(".terminal-pane") === null;

/** Something is in front that the user has to answer or close first. */
const isAsking = (): boolean =>
  document.querySelector("dialog[open], .work-popover:popover-open") !== null;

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
    const { activeElement } = document;
    const isLost = activeElement === document.body || activeElement === it;
    // A field for a name says itself where the keyboard goes after it.
    if (isLost && !isTurning && !it.matches(".tab-field")) rest();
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
