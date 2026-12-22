// While a list is above it, the message box stays at the lower edge of the
// screen. The browser doesn't count that: whenever it brings into view where the
// keyboard is, it scrolls to where the box would be otherwise. The box doesn't
// move by that, but the top of the list is gone.

function isInView(box: Element, screen: Element): boolean {
  const { top, bottom } = box.getBoundingClientRect();
  const view = screen.getBoundingClientRect();
  return top >= view.top && bottom <= view.bottom;
}

/** Puts the keyboard into the box, and scrolls only when it can't be seen. */
export function giveKeys(box: HTMLElement): void {
  box.focus({ preventScroll: true });
  const screen = box.closest(".screen");
  if (screen && !isInView(box, screen))
    box.scrollIntoView({ block: "nearest" });
}

/** Typing in a box that is in view moves nothing around it. */
export function keepPlace(card: HTMLElement): () => void {
  const screen = card.closest(".screen");
  let isKept = false;
  const stay = ({ target }: Event) => {
    // More than one key can come before the next picture is drawn.
    if (isKept || !screen || !(target instanceof HTMLTextAreaElement)) return;
    if (!isInView(target, screen)) return;
    isKept = true;
    const { scrollTop } = screen;
    // It has scrolled by then, and nothing of that has been drawn.
    requestAnimationFrame(() => {
      isKept = false;
      if (target.isConnected) screen.scrollTop = scrollTop;
    });
  };
  const events = ["keydown", "beforeinput"];
  for (const event of events) card.addEventListener(event, stay);
  return () => {
    for (const event of events) card.removeEventListener(event, stay);
  };
}
