// The keys of the work area, in one list. Command is never for a program that
// runs in a terminal (see emulator/view.ts), so all of them have it, and they
// work wherever the keyboard is.
//
// Those of the menu bar are in main/menu.ts. A test looks that no key is in both.

export type Action =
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
  | "drawer";

/** Those that the area itself does. What is beside it hears of its own key. */
export type AreaAction = Exclude<Action, "drawer">;

export interface Key {
  /** As `KeyboardEvent.key` has it without other keys. */
  key: string;
  /** Where it is, because with Option or Shift it writes something else. */
  code: string;
  shift?: true;
  option?: true;
  /** It goes on while the key is held down. */
  repeats?: true;
  /** In a text field it moves the cursor, and does that there. */
  isForText?: true;
}

export const KEYS: Readonly<Record<Action, Key>> = {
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
};

type Pressed = Pick<
  KeyboardEvent,
  "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"
>;

/** What a key press is for, if it is for the work area. */
export function actionOf(event: Pressed): Action | undefined {
  if (!event.metaKey || event.ctrlKey) return undefined;
  for (const [action, { key, code, shift, option }] of Object.entries(KEYS)) {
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

const SIGNS: Readonly<Record<string, string>> = {
  Enter: "\u{21a9}",
  ArrowLeft: "\u{2190}",
  ArrowRight: "\u{2192}",
  ArrowUp: "\u{2191}",
  ArrowDown: "\u{2193}",
};

/** As macOS writes it, such as "⇧⌘D". */
export function signsOf(action: Action): string {
  const { key, shift, option } = KEYS[action];
  return [
    option ? "\u{2325}" : "",
    shift ? "\u{21e7}" : "",
    "\u{2318}",
    SIGNS[key] ?? key.toUpperCase(),
  ].join("");
}

/** For `aria-keyshortcuts`, such as "Shift+Meta+D". */
export function shortcutOf(action: Action): string {
  const { key, shift, option } = KEYS[action];
  return [
    ...(option ? ["Alt"] : []),
    ...(shift ? ["Shift"] : []),
    "Meta",
    key.length === 1 ? key.toUpperCase() : key,
  ].join("+");
}
