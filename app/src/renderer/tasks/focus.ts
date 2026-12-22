// Where the keyboard goes on after the user did something to a task. It goes
// nowhere for any other reason: what arrives by itself never comes through here.

import { keepFocus } from "../settings/parts/messages.ts";

/** The page or the message that something is in. The rest may be drawn again. */
export const rootOf = (inside: Element | null): Element | null =>
  inside?.closest(".plan, .message") ?? null;

/** Once the page has been drawn again. */
function soon(find: () => HTMLElement | null | undefined): void {
  requestAnimationFrame(() => {
    const found = find();
    if (found) found.focus();
    else keepFocus();
  });
}

const rowIn = (root: Element | null, id: string) =>
  root?.querySelector<HTMLElement>(`[data-task="${id}"] .task-open`);

export const focusTask = (root: Element | null, id: string): void =>
  soon(() => rowIn(root, id));

/**
 * It stands elsewhere now, and the browser took the keyboard from it on the way.
 * At once, because the next key may be coming already.
 */
export function stayWith(root: Element | null, id: string): void {
  const { activeElement: now } = document;
  if (now === null || now === document.body) rowIn(root, id)?.focus();
}

/** Something that has just been opened. */
export const focusIn = (within: Element | null, selector: string): void =>
  soon(() => within?.querySelector<HTMLElement>(selector));

/** The field that a task is called by, in its form. */
export const focusForm = (root: Element | null, id: string): void =>
  soon(() => {
    const form = root?.querySelector<HTMLElement>(`[data-form="${id}"]`);
    form?.scrollIntoView({ block: "nearest" });
    return form?.querySelector("input");
  });

export const focusAdd = (root: Element | null): void =>
  soon(() => root?.querySelector<HTMLElement>("[data-add-task]"));

/**
 * The one that comes after this one, or before it, or the button that adds one.
 * For when this one is about to go.
 */
export function focusNext(root: Element | null, id: string): () => void {
  const all = [
    ...(root?.querySelectorAll<HTMLElement>("[data-task] .task-open") ?? []),
  ];
  const at = all.findIndex(
    (it) => it.closest<HTMLElement>("[data-task]")?.dataset.task === id,
  );
  const next = [all[at + 1], all[at - 1]].map(
    (it) => it?.closest<HTMLElement>("[data-task]")?.dataset.task,
  );
  return () =>
    soon(() => {
      for (const id of next) {
        const row = id && rowIn(root, id);
        if (row) return row;
      }
      return root?.querySelector<HTMLElement>(
        "[data-add-task], [data-form] input",
      );
    });
}
