// Everything on display in which a text can be looked for, and which of it is meant
// by the keys: what has the keyboard, or had it last.

export interface Findable {
  /** In the page next to what it looks through. */
  element: HTMLElement;
  /** Show the field, with the keyboard in it. */
  open(): void;
  /** Go to the next one, the way Enter does, or back. */
  step(by: 1 | -1): void;
}

/** The one that was used last is the last. */
const all: Findable[] = [];

/** Whatever is in the same tab belongs to it, such as the field for a message. */
const around = ({ element }: Findable): Element =>
  element.closest(".tab-panel") ?? element.parentElement ?? element;

export function register(it: Findable): () => void {
  // Once for all of them, however often it is asked for.
  document.addEventListener("focusin", use);
  all.unshift(it);
  return () => {
    all.splice(all.indexOf(it), 1);
  };
}

export function findable(): Findable | undefined {
  const seen = all.filter((it) => around(it).checkVisibility());
  const { activeElement } = document;
  return seen.find((it) => around(it).contains(activeElement)) ?? seen.at(-1);
}

function use({ target }: FocusEvent): void {
  const it = all.find((it) => around(it).contains(target as Node));
  if (it === undefined || it === all.at(-1)) return;
  all.splice(all.indexOf(it), 1);
  all.push(it);
}
