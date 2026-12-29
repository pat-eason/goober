import type { MenuItemConstructorOptions } from "electron";
import { expect, test, vi } from "vitest";
import {
  type Action,
  actionOf,
  isKeptFromPrograms,
  KEYS,
  keyOfTab,
  shortcutOf,
  signsOf,
} from "./keys.ts";

let menu: MenuItemConstructorOptions[] = [];
vi.mock("electron", () => ({
  Menu: {
    buildFromTemplate: (template: MenuItemConstructorOptions[]) => template,
    setApplicationMenu: (template: MenuItemConstructorOptions[]) => {
      menu = template;
    },
  },
}));
const { setMenu } = await import("../../main/menu.ts");

/**
 * The keys of the entries that macOS and Electron have in every app, which the
 * menu only names by their role.
 */
const OF_ROLES: Readonly<Record<string, readonly string[]>> = {
  appMenu: [],
  about: [],
  services: [],
  hide: ["Meta+H"],
  hideOthers: ["Alt+Meta+H"],
  unhide: [],
  quit: ["Meta+Q"],
  togglefullscreen: ["Control+Meta+F"],
  reload: ["Meta+R"],
  toggleDevTools: ["Alt+Meta+I"],
  editMenu: [],
  undo: ["Meta+Z"],
  redo: ["Shift+Meta+Z"],
  cut: ["Meta+X"],
  copy: ["Meta+C"],
  paste: ["Meta+V"],
  pasteAndMatchStyle: ["Alt+Shift+Meta+V"],
  delete: [],
  selectAll: ["Meta+A"],
  windowMenu: ["Meta+M"],
  // Its field that looks for entries of the menus.
  help: ["Shift+Meta+/"],
};

const ORDER = ["Control", "Alt", "Shift", "Meta"];
/** As `aria-keyshortcuts` writes it, so that both lists can be compared. */
function written(accelerator: string): string {
  const parts = accelerator
    .split("+")
    .map((part) => (part === "Command" ? "Meta" : part));
  const key = parts.pop() as string;
  return [...ORDER.filter((it) => parts.includes(it)), key].join("+");
}

function keysOf(items: readonly MenuItemConstructorOptions[]): string[] {
  return items.flatMap(({ role, accelerator, submenu }) => {
    const own = accelerator === undefined ? [] : [written(accelerator)];
    const ofRole = role === undefined ? [] : OF_ROLES[role];
    // One without its keys here could be twice, and nobody would notice.
    if (ofRole === undefined) throw new Error(`which keys has ${role}?`);
    return [
      ...own,
      ...ofRole,
      ...(Array.isArray(submenu) ? keysOf(submenu) : []),
    ];
  });
}

const actions = Object.keys(KEYS) as Action[];

test("new_terminal_placement: no key is there twice, in the menu bar or here", () => {
  for (const development of [false, true]) {
    setMenu(development, () => {});
    // Those that are in the menu too are there once, for the same thing.
    const own = actions.filter((action) => !KEYS[action].inMenu);
    const all = [...keysOf(menu), ...own.map(shortcutOf)];
    const twice = all.filter((key, at) => all.indexOf(key) !== at);
    expect(twice).toEqual([]);
  }
  expect(keysOf(menu)).toContain("Meta+N");
  // The way to what waits is one for the whole app, and not another one here.
  expect(keysOf(menu).filter((key) => key === "Meta+U")).toHaveLength(1);
});

test("session_and_tab_keys: the menu bar has the same key for the same thing", () => {
  let chosen: string | undefined;
  setMenu(false, (choice) => {
    chosen = choice;
  });
  const all = (items: readonly MenuItemConstructorOptions[]) =>
    items.flatMap((item): MenuItemConstructorOptions[] => [
      item,
      ...(Array.isArray(item.submenu) ? all(item.submenu) : []),
    ]);
  const entries = all(menu);
  const both = actions.filter((action) => KEYS[action].inMenu);
  expect(both).toHaveLength(14);
  for (const action of both) {
    const key = shortcutOf(action);
    const entry = entries.find(
      ({ accelerator }) => accelerator && written(accelerator) === key,
    );
    (entry?.click as (() => void) | undefined)?.();
    expect(chosen, key).toBe(action);
  }
});

test("session_and_tab_keys: Control and Tab is for the app, and Tab is not", () => {
  const press = (more: Partial<KeyboardEvent>) => ({
    key: "Tab",
    code: "Tab",
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...more,
  });
  const forApp = press({ ctrlKey: true });
  expect(actionOf(forApp)).toBe("next_session");
  expect(isKeptFromPrograms(forApp)).toBe(true);
  const back = press({ ctrlKey: true, shiftKey: true });
  expect(actionOf(back)).toBe("previous_session");
  // Everything else with Control is the program's, and so is Tab alone.
  const c = { key: "c", code: "KeyC", ctrlKey: true };
  const digit = { key: "1", code: "Digit1", ctrlKey: true };
  const others = [{}, { shiftKey: true }, { altKey: true }, c, digit];
  for (const other of others)
    expect(isKeptFromPrograms(press(other))).toBe(false);
  // On a French keyboard the digits need Shift.
  const french = { key: "&", code: "Digit1", metaKey: true };
  expect(actionOf(press(french))).toBe("tab_1");
  expect(signsOf("previous_session")).toBe("\u{2303}\u{21e7}\u{21e5}");
  expect(signsOf("last_tab")).toBe("\u{2318}9");
});

test("new_terminal_placement: Command and D is to the right, with Shift below", () => {
  const press = (more: Partial<KeyboardEvent>) =>
    actionOf({
      key: "d",
      code: "KeyD",
      metaKey: true,
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      ...more,
    });
  expect(press({})).toBe("split_right");
  expect(press({ key: "D", shiftKey: true })).toBe("split_below");
  // Without Command it is the program's, and Control with it is nobody's here.
  expect(press({ metaKey: false })).toBeUndefined();
  expect(press({ ctrlKey: true })).toBeUndefined();
  expect(press({ altKey: true })).toBeUndefined();
});

test("every key finds what it is for, also where another keyboard has it", () => {
  for (const action of actions) {
    const { key, code, shift = false, option = false, control } = KEYS[action];
    const held = {
      metaKey: control !== true,
      ctrlKey: control === true,
      altKey: option,
      shiftKey: shift,
    };
    expect(actionOf({ key, code, ...held })).toBe(action);
    // With Option, macOS writes another character.
    if (option) expect(actionOf({ key: "\u{b5}", code, ...held })).toBe(action);
    // On a Dvorak keyboard the letter is somewhere else.
    else if (/^[a-z]$/.test(key))
      expect(actionOf({ key, code: "KeyQ", ...held })).toBe(action);
  }
});

test("the number of a tab is that of the key that leads there", () => {
  const numbers = (count: number) =>
    Array.from({ length: count }, (_, at) => {
      const action = keyOfTab(at, count);
      return action && KEYS[action].key;
    });
  expect(numbers(3)).toEqual(["1", "2", "3"]);
  expect(numbers(9).at(-1)).toBe("9");
  // The last one always has a key, and those before it from the ninth on don't.
  expect(numbers(11).slice(7)).toEqual(["8", undefined, undefined, "9"]);
});

test("a key is written as macOS has it, and for a screen reader", () => {
  expect(signsOf("split_below")).toBe("\u{21e7}\u{2318}D");
  expect(signsOf("move_earlier")).toBe("\u{2325}\u{21e7}\u{2318}\u{2190}");
  expect(shortcutOf("split_below")).toBe("Shift+Meta+D");
  expect(shortcutOf("move_earlier")).toBe("Alt+Shift+Meta+ArrowLeft");
});

test("no key makes the page larger: text has its sizes in the settings", () => {
  for (const development of [true, false]) {
    setMenu(development, () => {});
    const all = menu.flatMap((entry) => [
      entry,
      ...(Array.isArray(entry.submenu) ? entry.submenu : []),
    ]);
    expect(all.length).toBeGreaterThan(10);
    expect(all.filter(({ role }) => /zoom(in|out)$/i.test(role ?? ""))).toEqual(
      [],
    );
    expect(
      all.filter(({ accelerator }) => /(Plus|[=+-])$/.test(`${accelerator}`)),
    ).toEqual([]);
  }
});
