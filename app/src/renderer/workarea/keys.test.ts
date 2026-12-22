import type { MenuItemConstructorOptions } from "electron";
import { expect, test, vi } from "vitest";
import { type Action, actionOf, KEYS, shortcutOf, signsOf } from "./keys.ts";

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
  resetZoom: ["Meta+0"],
  zoomIn: ["Meta+Plus", "Shift+Meta+="],
  zoomOut: ["Meta+-"],
  togglefullscreen: ["Control+Meta+F"],
  reload: ["Meta+R"],
  toggleDevTools: ["Alt+Meta+I"],
  editMenu: [
    ...["Meta+Z", "Shift+Meta+Z", "Meta+X", "Meta+C", "Meta+V", "Meta+A"],
    "Alt+Shift+Meta+V",
  ],
  windowMenu: ["Meta+M"],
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
    const all = [...keysOf(menu), ...actions.map(shortcutOf)];
    const twice = all.filter((key, at) => all.indexOf(key) !== at);
    expect(twice).toEqual([]);
  }
  expect(keysOf(menu)).toContain("Meta+N");
  // The way to what waits is one for the whole app, and not another one here.
  expect(keysOf(menu).filter((key) => key === "Meta+U")).toHaveLength(1);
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
    const { key, code, shift = false, option = false } = KEYS[action];
    const held = {
      metaKey: true,
      ctrlKey: false,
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

test("a key is written as macOS has it, and for a screen reader", () => {
  expect(signsOf("split_below")).toBe("\u{21e7}\u{2318}D");
  expect(signsOf("move_earlier")).toBe("\u{2325}\u{21e7}\u{2318}\u{2190}");
  expect(shortcutOf("split_below")).toBe("Shift+Meta+D");
  expect(shortcutOf("move_earlier")).toBe("Alt+Shift+Meta+ArrowLeft");
});
