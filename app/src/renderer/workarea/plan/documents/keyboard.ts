// Where the keyboard goes on when what had it is gone.

/**
 * What had the keyboard can go away without a click on something else: the button
 * that asked, and then what said that somebody is writing.
 */
export function keepKeyboard(box: HTMLElement | null) {
  const left = ({ target }: FocusEvent) =>
    // The browser says it just before the element goes.
    queueMicrotask(() => {
      const isGone = target instanceof Element && !target.isConnected;
      if (isGone && document.activeElement === document.body)
        box?.focus({ preventScroll: true });
    });
  box?.addEventListener("focusout", left);
  return () => box?.removeEventListener("focusout", left);
}
