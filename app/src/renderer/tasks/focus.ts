// Where the keyboard goes on after the user did something to a task. It goes
// nowhere for any other reason: what arrives by itself never comes through here.

import { keepFocus } from "../settings/parts/messages.ts";

/** The page or the message that something is in. The rest may be drawn again. */
export const rootOf = (inside: Element | null): Element | null =>
  inside?.closest(".plan, .message") ?? null;

const FIELD = "input, textarea, [contenteditable]";

/**
 * Once the page has been drawn again. The keyboard was at `before` when the user
 * did it. Whoever is in another field by now stays there, or what they are typing
 * would end up in two places.
 */
function soon(
  find: () => HTMLElement | null | undefined,
  before = document.activeElement,
): void {
  requestAnimationFrame(() => {
    const { activeElement: now } = document;
    if (now !== before && now?.matches(FIELD)) return;
    const found = find();
    if (found) found.focus();
    else keepFocus();
  });
}

const rowIn = (root: Element | null, id: string) =>
  root?.querySelector<HTMLElement>(
    `[data-task="${id}"] .task-open, [data-suggestion="${id}"]`,
  );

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

/**
 * The suggestion after this one, or before it, for when this one is answered. It
 * goes to the suggestion and not to one of its buttons: whoever presses Return
 * again adds nothing that they haven't seen. After the last one it goes to what
 * they are all under.
 */
export function focusNextSuggestion(
  root: Element | null,
  id: string,
): () => void {
  const all = [
    ...(root?.querySelectorAll<HTMLElement>("[data-suggestion]") ?? []),
  ].map((it) => it.dataset.suggestion);
  const at = all.indexOf(id);
  const next = [all[at + 1], all[at - 1]];
  const before = document.activeElement;
  return () =>
    soon(() => {
      for (const id of next) {
        const card = root?.querySelector<HTMLElement>(
          `[data-suggestion="${id}"]`,
        );
        if (card) return card;
      }
      return (
        root?.querySelector<HTMLElement>("[data-suggestions]") ??
        rowIn(root, id) ??
        root?.querySelector<HTMLElement>("[data-add-task]")
      );
    }, before);
}

/** They can be far below the tasks. */
export const focusSuggestions = (root: Element | null): void =>
  soon(() => {
    const it = root?.querySelector<HTMLElement>("[data-suggestions]");
    it?.scrollIntoView({ block: "start" });
    return it;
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
  const before = document.activeElement;
  return () =>
    soon(() => {
      for (const id of next) {
        const row = id && rowIn(root, id);
        if (row) return row;
      }
      return root?.querySelector<HTMLElement>(
        "[data-add-task], [data-form] input",
      );
    }, before);
}
