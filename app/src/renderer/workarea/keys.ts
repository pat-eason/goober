// The keys of the work area and those that lead from one session to the next, in
// one list. Command is never for a program that runs in a terminal (see
// emulator/view.ts), so nearly all of them have it, and they work wherever the
// keyboard is.
//
// The other keys of the menu bar are in main/menu.ts. A test looks that no key
// is for two things.

import type { TabChoice } from "../../preload/api.ts";

export type Action =
  | TabChoice
  | "next_session"
  | "previous_session"
  | "new_terminal"
  | "new_run"
  | "split_right"
  | "split_below"
  | "close_tab"
  | "rename"
  | "move_to"
  | "fill"
  | "earlier_tab"
  | "later_tab"
  | "move_earlier"
  | "move_later"
  | "pane_left"
  | "pane_right"
  | "pane_above"
  | "pane_below"
  | "tab_row"
  | "list"
  | "drawer"
  | "find_in_files"
  | "find"
  | "find_next"
  | "find_before";

/** Those that the area itself does. What is beside it hears of its own keys. */
export type AreaAction = Exclude<
  Action,
  | "drawer"
  | "find_in_files"
  | "find"
  | "find_next"
  | "find_before"
  | "next_session"
  | "previous_session"
>;

export interface Key {
  /** As `KeyboardEvent.key` has it without other keys. */
  key: string;
  /** Where it is, because with Option or Shift it writes something else. */
  code: string;
  shift?: true;
  option?: true;
  /** In place of Command. Then a program in a terminal doesn't get this key. */
  control?: true;
  /** The menu bar has it as well, for whoever looks for it there. */
  inMenu?: true;
  /** It goes on while the key is held down. */
  repeats?: true;
  /** In a text field it moves the cursor, and does that there. */
  isForText?: true;
}

const digit = (at: number): Key => ({
  key: `${at}`,
  code: `Digit${at}`,
  inMenu: true,
});

export const KEYS: Readonly<Record<Action, Key>> = {
  // As in a browser: from one to the next, and to one by its number.
  next_session: { key: "Tab", code: "Tab", control: true, inMenu: true },
  previous_session: {
    key: "Tab",
    code: "Tab",
    control: true,
    shift: true,
    inMenu: true,
  },
  tab_1: digit(1),
  tab_2: digit(2),
  tab_3: digit(3),
  tab_4: digit(4),
  tab_5: digit(5),
  tab_6: digit(6),
  tab_7: digit(7),
  tab_8: digit(8),
  last_tab: digit(9),
  new_terminal: { key: "t", code: "KeyT" },
  new_run: { key: "t", code: "KeyT", option: true },
  split_right: { key: "d", code: "KeyD" },
  split_below: { key: "d", code: "KeyD", shift: true },
  close_tab: { key: "w", code: "KeyW" },
  rename: { key: "r", code: "KeyR", option: true },
  move_to: { key: "m", code: "KeyM", option: true },
  fill: { key: "Enter", code: "Enter", shift: true },
  earlier_tab: { key: "[", code: "BracketLeft", shift: true, repeats: true },
  later_tab: { key: "]", code: "BracketRight", shift: true, repeats: true },
  move_earlier: {
    key: "ArrowLeft",
    code: "ArrowLeft",
    shift: true,
    option: true,
    repeats: true,
    isForText: true,
  },
  move_later: {
    key: "ArrowRight",
    code: "ArrowRight",
    shift: true,
    option: true,
    repeats: true,
    isForText: true,
  },
  pane_left: { key: "ArrowLeft", code: "ArrowLeft", option: true },
  pane_right: { key: "ArrowRight", code: "ArrowRight", option: true },
  pane_above: { key: "ArrowUp", code: "ArrowUp", option: true },
  pane_below: { key: "ArrowDown", code: "ArrowDown", option: true },
  tab_row: { key: "ArrowUp", code: "ArrowUp", isForText: true },
  list: { key: "p", code: "KeyP" },
  // Where other editors have what is at that side of the window.
  drawer: { key: "b", code: "KeyB", option: true },
  find_in_files: { key: "f", code: "KeyF", shift: true },
  // As everywhere on a Mac: in what is in front, and on from one to the next.
  find: { key: "f", code: "KeyF", inMenu: true },
  find_next: { key: "g", code: "KeyG", inMenu: true, repeats: true },
  find_before: {
    key: "g",
    code: "KeyG",
    shift: true,
    inMenu: true,
    repeats: true,
  },
};

const NUMBERED = [
  "tab_1",
  "tab_2",
  "tab_3",
  "tab_4",
  "tab_5",
  "tab_6",
  "tab_7",
  "tab_8",
] as const satisfies readonly TabChoice[];

/** The key that leads to the tab at this place, if there is one. */
export const keyOfTab = (at: number, count: number): TabChoice | undefined =>
  NUMBERED[at] ?? (at === count - 1 ? "last_tab" : undefined);

type Pressed = Pick<
  KeyboardEvent,
  "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
>;

/** What a key press is for, if it is one of these. */
export function actionOf(event: Pressed): Action | undefined {
  // One of the two, and never both.
  if (event.metaKey === event.ctrlKey) return undefined;
  for (const [action, it] of Object.entries(KEYS)) {
    const { key, code, shift, option, control } = it;
    if (event.ctrlKey !== (control ?? false)) continue;
    if (event.shiftKey !== (shift ?? false)) continue;
    if (event.altKey !== (option ?? false)) continue;
    // A letter is where the user's keyboard has it, unless Option hides it.
    const isLetter = /^[a-z]$/.test(event.key.toLowerCase());
    const isIt = isLetter
      ? event.key.toLowerCase() === key
      : event.code === code;
    if (isIt) return action as Action;
  }
  return undefined;
}

/** Whether it is for the app although Control is for whatever runs in a terminal. */
export function isKeptFromPrograms(event: Pressed): boolean {
  const action = actionOf(event);
  return action !== undefined && KEYS[action].control === true;
}

const SIGNS: Readonly<Record<string, string>> = {
  Tab: "\u{21e5}",
  Enter: "\u{21a9}",
  ArrowLeft: "\u{2190}",
  ArrowRight: "\u{2192}",
  ArrowUp: "\u{2191}",
  ArrowDown: "\u{2193}",
};

/** As macOS writes it, such as "⇧⌘D". */
export function signsOf(action: Action): string {
  const { key, shift, option, control } = KEYS[action];
  return [
    control ? "\u{2303}" : "",
    option ? "\u{2325}" : "",
    shift ? "\u{21e7}" : "",
    control ? "" : "\u{2318}",
    SIGNS[key] ?? key.toUpperCase(),
  ].join("");
}

/** For `aria-keyshortcuts`, such as "Shift+Meta+D". */
export function shortcutOf(action: Action): string {
  const { key, shift, option, control } = KEYS[action];
  return [
    ...(control ? ["Control"] : []),
    ...(option ? ["Alt"] : []),
    ...(shift ? ["Shift"] : []),
    ...(control ? [] : ["Meta"]),
    key.length === 1 ? key.toUpperCase() : key,
  ].join("+");
}
