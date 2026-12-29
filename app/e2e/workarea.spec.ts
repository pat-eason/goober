// The work area as somebody uses it: opening, naming, arranging and closing tabs,
// with real shells in the real engine. What waits, and what tabs say about it, is
// in workarea-marks.spec.ts.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { LayoutNode, LayoutTab } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import {
  type Action,
  KEYS,
  shortcutOf,
} from "../src/renderer/workarea/keys.ts";
import {
  type Move,
  planDrop,
} from "../src/renderer/workarea/layout/plan-drop.ts";
import {
  anyLayout,
  counted,
  countedIds,
  everyMove,
  seeded,
} from "../src/renderer/workarea/testing/layouts.ts";
import { Desk, paneOf, splitOf, tabOf } from "./desk.ts";
import { atRest, got, paste, screenOf } from "./terminals.ts";
import { startRun, TOOL } from "./tools.ts";
import { expect, test, toSize, violations } from "./workspace.ts";

const SESSION = "Payment step, Session";

/** The lines between panes. The sidebar has one of its own. */
const dividers = (desk: Desk): Locator =>
  desk.page.locator(".work-divider[role=separator]");

/** Counts how often the app looks at a terminal from the beginning. */
async function countLooks(page: Page): Promise<() => Promise<number>> {
  await page.evaluate(() => {
    const looks = { count: 0 };
    Object.assign(window, { looks });
    const heard = (event: MessageEvent) => {
      looks.count += event.ports.length;
    };
    window.addEventListener("message", heard, true);
  });
  return () =>
    page.evaluate(
      () => (window as unknown as { looks: { count: number } }).looks.count,
    );
}

/** Writes each size that it is told into a file, and the first one too. */
const COUNTS_SIZES = `
$| = 1;
my $file = "$ENV{HOME}/sizes-$ARGV[0]";
sub note { open(my $to, '>>', $file) or die; print $to scalar(\`stty size\`); close $to }
$SIG{WINCH} = \\&note;
note();
print "up";
sleep 60 while 1;
`;
const sizesOf = (desk: Desk, name: string): string[] => {
  const path = join(desk.ws.goober.dir, "home", `sizes-${name}`);
  if (!existsSync(path)) return [];
  return readFileSync(path, "utf8").trim().split("\n");
};
async function countSizes(desk: Desk, name: string): Promise<void> {
  await desk.script("sizes.pl", COUNTS_SIZES);
  await desk.type(`clear; exec perl ~/sizes.pl ${name}`);
  await desk.reads(/^up/m);
}

test("new_terminal_placement: to the right, below, and as a tab", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.shows(`[${SESSION}]`);
  await desk.terminalBy("Meta+t");
  await desk.shows(`${SESSION} [Terminal 1]`);
  await desk.terminalBy("Meta+d");
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2]`);
  await desk.terminalBy("Meta+Shift+d");
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2] | [Terminal 3]`);
  const [first, second, third] = await desk.rows.evaluateAll((rows) =>
    rows.map((row) => row.getBoundingClientRect()),
  );
  expect(second?.x).toBeGreaterThan((first?.x ?? 0) + 200);
  expect(second?.y).toBe(first?.y);
  expect(third?.x).toBe(second?.x);
  expect(third?.y).toBeGreaterThan((second?.y ?? 0) + 200);

  // The menus say the same, and lead to the same.
  await desk.page.getByRole("button", { name: "New tab" }).last().click();
  await desk.menu.getByRole("menuitem", { name: "Terminal" }).click();
  await desk.isReady();
  await desk.shows(
    `${SESSION} [Terminal 1] | [Terminal 2] | Terminal 3 [Terminal 4]`,
  );
  await desk.choose("New terminal to the right");
  await desk.isReady();
  await desk.shows(
    `${SESSION} [Terminal 1] | [Terminal 2] | Terminal 3 [Terminal 4] | [Terminal 5]`,
  );
});

test("new_terminal_placement: no key is for two things, in the menu bar and the work area", async ({
  ws,
}) => {
  const inMenus = await ws.goober.app.evaluate(({ Menu, MenuItem }) => {
    const found: string[] = [];
    const look = (items: InstanceType<typeof MenuItem>[]) => {
      for (const item of items) {
        const { getDefaultRoleAccelerator: ofRole } = item as unknown as {
          getDefaultRoleAccelerator?: () => string | undefined;
        };
        const key = item.accelerator ?? ofRole?.call(item);
        if (key) found.push(key);
        if (item.submenu) look(item.submenu.items);
      }
    };
    look(Menu.getApplicationMenu()?.items ?? []);
    return found;
  });
  expect(inMenus).toContain("Command+N");
  const sorted = (key: string) =>
    key
      .replace(/CommandOrControl|CmdOrCtrl|Command|Cmd|Meta/, "Command")
      .replace("Option", "Alt")
      .split("+")
      .sort()
      .join("+");
  const actions = Object.keys(KEYS) as Action[];
  const all = [...inMenus, ...actions.map(shortcutOf)].map(sorted);
  // Those that lead to a session or a tab are in both, for the same thing.
  expect(all.filter((key, at) => all.indexOf(key) !== at).sort()).toEqual(
    actions
      .filter((action) => KEYS[action].inMenu)
      .map((action) => sorted(shortcutOf(action)))
      .sort(),
  );
});

test("tab_rename: by a double click, the menu and a key, and back to Goober's name", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const field = desk.page.getByRole("textbox", { name: "Name for this tab" });
  await desk.terminalBy("Meta+t");
  await desk.tab("Terminal 1").dblclick();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Terminal 1");
  await desk.type("server");
  await desk.shows(`${SESSION} [server, Terminal]`);

  await desk.choose("Rename");
  await expect(field).toHaveValue("server");
  await field.fill("a\u{202e}b\u{200b}");
  await desk.press("Enter");
  await desk.shows(`${SESSION} [a<U+202E>b<U+200B>, Terminal]`);

  // Escape leaves the name alone, and the keyboard is back in the terminal.
  await expect(desk.tabs.last()).toBeFocused();
  await desk.panels.locator("textarea").focus();
  await desk.press("Meta+Alt+KeyR");
  await field.fill("something else");
  await desk.press("Escape");
  await expect(field).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
  await desk.shows(`${SESSION} [a<U+202E>b<U+200B>, Terminal]`);

  await desk.press("Meta+Alt+KeyR");
  await field.fill("");
  await desk.press("Enter");
  await desk.shows(`${SESSION} [Terminal 1]`);
  // Looking at a name of Goober's does not make it the user's.
  await desk.press("Meta+Alt+KeyR", "Enter");
  // The tab says it before the engine has it.
  await expect
    .poll(async () => {
      const { items } = await ws.call("terminal.list", {});
      return items.map(({ name }) => name);
    })
    .toEqual([null]);

  // The session is called what the session is called.
  await desk.tab(SESSION).dblclick();
  await expect(field).toHaveCount(0);
  await expect(desk.toast).toHaveText(
    /This tab is called by the name of what is in it\./,
  );
});

test("tab_rename: that of a coding run keeps its icon and mark, and all of it is there after a restart", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const run = await startRun(ws, desk.project);
  await run.works();
  await desk.takeAll();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent, at work]`);
  const icon = () =>
    desk.tabs.last().locator(".kind-icon").getAttribute("data-kind");
  expect(await icon()).toBe("coding_run");
  await desk.tabs.last().dblclick();
  await desk.type("Terminal 1");
  await desk.shows(`${SESSION} [Terminal 1, Coding agent, at work]`);
  expect(await icon()).toBe("coding_run");
  await run.asks();
  await desk.shows(`${SESSION} [Terminal 1, Coding agent, waiting for you]`);
  await desk.terminalBy("Meta+t");
  await desk.press("Meta+Alt+KeyR");
  await desk.type("server");

  await ws.restart();
  await desk.show();
  await desk.shows(
    `${SESSION} Terminal 1, ended, Coding agent [server, ended, Terminal]`,
  );
  // Without a name of the user's it is called by its tool.
  await desk.tabs.nth(1).dblclick();
  await desk.page.getByRole("textbox", { name: "Name for this tab" }).fill("");
  await desk.press("Enter");
  await desk.shows(
    `${SESSION} [${TOOL}, ended, Coding agent] server, ended, Terminal`,
  );
});

test("program_titles_off: only that of a coding tool is on a tab, and is kept with its run", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const events = await ws.page.evaluateHandle(() => {
    const seen: string[] = [];
    window.goober.subscribe(0, (message) => {
      seen.push(JSON.stringify(message));
    });
    return seen;
  });
  await desk.terminalBy("Meta+t");
  const CANARY = "canary-title-7f3a";
  const TITLE = "canary-tool-2b9e";
  // The three titles that there are, with both of their ends, and a bell.
  const escapes = `\u{1b}]0;${CANARY}\u{7}\u{1b}]1;${CANARY}\u{7}\u{1b}]2;${CANARY}\u{1b}\\\u{7}`;
  await desk.script("notes.txt", `${escapes}all of it\n`);
  await desk.type("cat ~/notes.txt");
  await desk.reads(/^all of it$/m);
  await desk.shows(`${SESSION} [Terminal 1]`);
  await expect(desk.page).not.toHaveTitle(new RegExp(CANARY));

  // That of a coding tool says what it works on. See terminal-title.spec.ts.
  const run = await startRun(ws, desk.project);
  await run.print(`${escapes.replaceAll(CANARY, TITLE)}written`);
  await desk.takeAll();
  await desk.reads(/written/);
  await desk.shows(`${SESSION} Terminal 1 [${TITLE}, ${TOOL}]`);

  // A user can call a terminal like a tool, and it is a terminal all the same.
  await desk.tab("Terminal 1").dblclick();
  await desk.type(TOOL);
  await desk.shows(`${SESSION} [${TOOL}, Terminal] ${TITLE}, ${TOOL}`);
  const icons = await desk.tabs.evaluateAll((tabs) =>
    tabs.map((tab) => tab.querySelector<HTMLElement>(".kind-icon")?.dataset),
  );
  expect(icons.map((it) => it?.kind)).toEqual([
    "session",
    "terminal",
    "coding_run",
  ]);

  expect(await events.jsonValue()).not.toHaveLength(0);
  expect((await events.jsonValue()).join()).not.toContain(CANARY);
  await ws.goober.close();
  await ws.goober.stopEngine();
  const files = readdirSync(ws.goober.dir, {
    recursive: true,
    withFileTypes: true,
  }).filter((it) => it.isFile() && !it.parentPath.includes("/home"));
  const databases = files.filter(({ name }) => /\.db|sqlite/.test(name));
  expect(databases.length).toBeGreaterThan(0);
  const holding = (title: string) =>
    files.filter(({ parentPath, name }) =>
      readFileSync(join(parentPath, name)).includes(title),
    );
  expect(holding(CANARY).map(({ name }) => name)).toEqual([]);
  // In no log and no other file.
  const kept = holding(TITLE);
  expect(kept).not.toHaveLength(0);
  expect(kept.filter((file) => !databases.includes(file))).toEqual([]);
});

test("arrange_by_menu_keys: in its row, into another pane and to every edge", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  // Alone there is nowhere to go, and nothing is offered.
  expect(await desk.places()).toEqual([]);
  for (const _ of [1, 2, 3]) await desk.terminalBy("Meta+t");
  await desk.shows(`${SESSION} Terminal 1 Terminal 2 [Terminal 3]`);

  // By a key, one place at a time, and no further than there is one.
  await desk.press("Alt+Shift+Meta+ArrowLeft");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 3] Terminal 2`);
  await desk.press(...Array(5).fill("Alt+Shift+Meta+ArrowLeft"));
  await desk.shows(`[Terminal 3] ${SESSION} Terminal 1 Terminal 2`);
  expect(await desk.places()).toEqual([
    "Later in its row",
    "To the left of this pane",
    "To the right of this pane",
    "Above this pane",
    "Below this pane",
  ]);

  await desk.moveTo("To the right of this pane");
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  await expect(desk.inUse).toHaveCount(1);
  // It is alone there, so its own pane and that side of the other one are no
  // other places.
  const places = await desk.places();
  expect(places).not.toContain("Into the pane with this pane");
  expect(places).not.toContain("To the right of Payment step");
  expect(places).toContain("Into the pane with Payment step");

  await desk.choose("Move to");
  await desk.menu.getByRole("button", { name: "Above Payment step" }).click();
  await desk.shows(`[Terminal 3] | [${SESSION}] Terminal 1 Terminal 2`);
  // Along the grid with the arrows alone.
  await desk.press("Meta+Alt+KeyM");
  const chosen = desk.menu.locator("button:focus");
  await expect(chosen).toHaveAccessibleName("Into the pane with Payment step");
  // Opened again before the browser has told anybody that it was closed, it has
  // the keyboard like the first time.
  await desk.menu.evaluate((menu) => {
    (menu as HTMLElement).hidePopover();
    const key = { code: "KeyM", key: "m", metaKey: true, altKey: true };
    const init = { ...key, bubbles: true, cancelable: true };
    document.body.dispatchEvent(new KeyboardEvent("keydown", init));
  });
  await expect(desk.menu).toBeVisible();
  await expect(chosen).toHaveAccessibleName("Into the pane with Payment step");
  await desk.press("Enter");
  await desk.shows(`${SESSION} Terminal 1 Terminal 2 [Terminal 3]`);

  // A whole pane goes with all of its tabs.
  await desk.moveTo("Below this pane");
  await desk.terminalBy("Meta+t");
  await desk.shows(
    `${SESSION} Terminal 1 [Terminal 2] | Terminal 3 [Terminal 4]`,
  );
  await desk.choose("Move this pane to");
  await desk.menu
    .getByRole("button", { name: "To the left of Terminal 2" })
    .click();
  await desk.shows(
    `Terminal 3 [Terminal 4] | ${SESSION} Terminal 1 [Terminal 2]`,
  );
  // And what is on display is what the engine has.
  await expect
    .poll(async () => (await desk.stored()).layout)
    .toMatchObject({ split: { direction: "row", ratio: 0.5 } });
  expect(await violations(desk.page)).toEqual([]);
});

test("resize_and_fill: the line between panes, by mouse and keys, and one pane for all", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+d");
  await desk.terminalBy("Meta+d");
  const lines = dividers(desk);
  await expect(lines).toHaveCount(2);
  const line = desk.page.getByRole("separator", {
    name: "Size of Payment step and Terminal 1",
  });
  const widths = () =>
    desk.rows.evaluateAll((rows) =>
      rows.map((row) => Math.round(row.getBoundingClientRect().width)),
    );
  const ratio = async () => {
    const { layout } = await desk.stored();
    return "split" in layout ? layout.split.ratio : undefined;
  };

  const box = await line.boundingBox();
  if (box === null) throw new Error("there is no line");
  const before = await widths();
  await desk.page.mouse.move(box.x + box.width / 2, box.y + 200);
  await desk.page.mouse.down();
  await desk.page.mouse.move(box.x + 120, box.y + 210, { steps: 4 });
  // It is seen, and not yet stored.
  await expect
    .poll(async () => (await widths())[0])
    .toBeGreaterThan((before[0] ?? 0) + 100);
  expect(await ratio()).toBe(0.5);
  await desk.page.mouse.up();
  await expect.poll(ratio).not.toBe(0.5);

  await line.dblclick();
  await expect
    .poll(async () => {
      const [a = 0, b = 0, c = 0] = await widths();
      return Math.max(a, b, c) - Math.min(a, b, c);
    })
    .toBeLessThanOrEqual(2);
  await expect.poll(ratio).toBeCloseTo(1 / 3, 2);

  await line.focus();
  await desk.press("ArrowRight", "ArrowRight");
  await expect(line).toHaveAttribute("aria-valuenow", "37");
  await expect.poll(ratio).toBeCloseTo(1 / 3 + 0.04, 2);
  await desk.press("Shift+ArrowLeft", "Escape");
  await expect(line).toHaveAttribute("aria-valuenow", "37");
  await desk.press("Enter");
  await expect(line).toHaveAttribute("aria-valuenow", "33");

  // One of them for the whole area, and back.
  await desk.tab("Terminal 1").click();
  const [, one = 0] = await widths();
  await desk.press("Meta+Shift+Enter");
  await expect(desk.rows).toHaveCount(1);
  await desk.shows("[Terminal 1]");
  expect((await widths())[0]).toBeGreaterThan(2.5 * one);
  const back = desk.page.getByRole("button", { name: "All panes" });
  await expect(back).toBeVisible();
  await back.click();
  const all = `[${SESSION}] | [Terminal 1] | [Terminal 2]`;
  await desk.shows(all);
  // Whoever goes to a tab behind it gets to see it, and where it is.
  await desk.press("Meta+Shift+Enter");
  await desk.shows("[Terminal 1]");
  await desk.press("Meta+p");
  await desk.menu.getByRole("menuitem", { name: "Terminal 2" }).click();
  await desk.shows(all);
  expect(await violations(desk.page)).toEqual([]);
});

test("close_rules: what runs is asked about, and closing a pane ends nothing", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const close = desk.page.locator(".tab-close");
  // The session has its tab for as long as there is a session.
  await expect(close).toHaveCount(0);
  await desk.press("Meta+w");
  await expect(desk.toast.last()).toHaveText(
    /This is the session itself, so its tab stays\./,
  );
  await desk.page
    .locator(".tab-bar")
    .getByRole("button", { name: "More for this tab" })
    .click();
  await expect(desk.menu).toContainText("so its tab stays");
  await expect(
    desk.menu.getByRole("menuitem", { name: "Close", exact: true }),
  ).toHaveCount(0);
  await desk.press("Escape");

  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+d");
  // Only what is in front can be closed with the mouse, one in each pane.
  await expect(close).toHaveCount(2);
  await desk.type("x=kept; sleep 100 &");
  await desk.reads(/^\[1\] \d+$/m);
  await desk.press("Meta+w");
  await expect(desk.dialog).toContainText('End "\u{2068}Terminal 2\u{2069}"?');
  await desk.dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(desk.inUse).toHaveCount(1);

  // The pane goes, and what was in it goes on behind what the other one shows.
  await desk.choose("Close this pane, keep its tabs");
  await desk.shows(`${SESSION} [Terminal 1] Terminal 2`);
  await desk.tab("Terminal 2").click();
  await desk.type("echo $x there");
  await desk.reads(/^kept there$/m);

  await desk.press("Meta+w");
  await desk.dialog.getByRole("button", { name: "End it" }).click();
  await desk.shows(`${SESSION} [Terminal 1]`);
  // Whoever closed it is where a next key press can go on.
  await expect(desk.inUse).toHaveCount(1);
  await desk.type("exit");
  await desk.shows(`${SESSION} [Terminal 1, ended]`);
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}]`);
  await expect(desk.dialog).toHaveCount(0);
});

test("close_rules: the tab of a coding run asks for as long as it is at work", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const run = await startRun(ws, desk.project);
  await run.works();
  await desk.takeAll();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent, at work]`);
  const close = desk.page.locator(".tab-close");
  const entry = desk.menu.getByRole("menuitem", { name: "Close", exact: true });
  const openMenu = () =>
    desk.page.getByRole("button", { name: "More for this tab" }).click();
  await expect(close).toHaveCount(1);
  await openMenu();
  await expect(entry).toBeVisible();
  await desk.press("Escape");
  await expect(entry).toBeHidden();
  await desk.tabs.last().focus();
  for (const key of ["Meta+w", "Delete"]) {
    await desk.press(key);
    await expect(desk.dialog).toContainText("Something still goes on in it");
    await desk.dialog.getByRole("button", { name: "Cancel" }).click();
    // For as long as it asks, no key goes past it.
    await expect(desk.dialog).toHaveCount(0);
    await desk.tabs.last().focus();
  }
  expect(await run.state()).toBe("working");

  await run.ends();
  await desk.shows(`${SESSION} [${TOOL}, ended, Coding agent]`);
  await expect(close).toHaveCount(1);
  await openMenu();
  await expect(entry).toBeVisible();
  await entry.click();
  await desk.shows(`[${SESSION}]`);
  await expect(desk.dialog).toHaveCount(0);
});

test("moving_keeps_screens: nothing is attached again, and no line is lost", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const looks = await countLooks(desk.page);
  await desk.terminalBy("Meta+t");
  await desk.type("clear; seq -f 'line %g' 1 12");
  await desk.reads(/^line 12$/m);
  await desk.terminalBy("Meta+d");
  // It writes while everything around it, and it itself, is moved, and for as
  // long as that takes. A few screens of it are there in any case.
  await desk.script(
    "stream.pl",
    `$| = 1; my $n = 0; until ($n >= 100 &&-e "$ENV{HOME}/enough") { $n++; print "n$n.\\n"; select(undef, undef, undef, 0.02) } print "over: $n\\n"; sleep 60 while 1;`,
  );
  await desk.type("clear; exec perl ~/stream.pl");
  await desk.reads(/^n\d+\.$/m);
  expect(await looks()).toBe(2);
  const still = desk.terminal("Terminal 1");
  const same = await still.elementHandle();
  const before = await screenOf(still);

  const stream = desk.terminal("Terminal 2");
  await desk.moveTo("Below Terminal 1");
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2]`);
  await desk.moveTo("Into the pane with Terminal 1");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);
  await desk.press("Alt+Shift+Meta+ArrowLeft");
  await desk.shows(`${SESSION} [Terminal 2] Terminal 1`);
  await desk.moveTo("To the left of this pane");
  await desk.shows(`[Terminal 2] | ${SESSION} [Terminal 1]`);
  await desk.press("Meta+Shift+Enter");
  await desk.press("Meta+Shift+Enter");
  await expect(desk.rows).toHaveCount(2);

  await desk.script("enough", "");
  await desk.reads(/^over: \d+$/m, stream);
  const lines = Number(/^over: (\d+)$/m.exec(await screenOf(stream))?.[1]);
  // Each terminal was looked at once, and it is the same one on the page.
  expect(await looks()).toBe(2);
  expect(await still.evaluate((now, then) => now === then, same)).toBe(true);
  await expect.poll(() => screenOf(still)).toBe(before);
  // Every line of the stream is there, once. The next page is read when it shows.
  const numbered = async () =>
    (await screenOf(stream)).split("\n").filter((it) => /^n\d+\.$/.test(it));
  const found = await numbered();
  while (found[0] !== "n1.") {
    const first = found[0];
    await desk.press("Shift+PageUp");
    await expect.poll(async () => (await numbered())[0]).not.toBe(first);
    const page = await numbered();
    found.unshift(...page.filter((line) => !found.includes(line)));
  }
  expect(found).toEqual(
    Array.from({ length: lines }, (_, at) => `n${at + 1}.`),
  );
});

/** A shell that is made smaller while it draws its first prompt leaves a sign. */
test("resize_once_at_the_end: a new shell starts with the size that it keeps", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  // How large a character is, is known once there was a terminal.
  await desk.terminalBy("Meta+t");
  await atRest(desk.page);
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}]`);
  // It reads this file before anything else.
  const note = 'stty size >> "$HOME/sizes-start"';
  const first = `${note}\nTRAPWINCH() { ${note} }\n`;
  await writeFile(join(ws.goober.dir, "home/.zshenv"), first);
  // Now no other one is on the page that could be measured.
  await desk.terminalBy("Meta+t");
  await desk.type("stty size");
  await desk.reads(/^\d+ \d+$/m);
  const now = (await screenOf(desk.inUse)).match(/^\d+ \d+$/m)?.[0];
  expect(sizesOf(desk, "start")).toEqual([now]);
});

test("resize_once_at_the_end: a program hears of a move once, when it is over", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  await countSizes(desk, "left");
  await desk.terminalBy("Meta+d");
  await countSizes(desk, "right");
  // The first one got a neighbour, which was one change.
  await expect.poll(() => sizesOf(desk, "left").length).toBe(2);
  expect(sizesOf(desk, "right")).toHaveLength(1);

  const line = dividers(desk);
  const box = await line.boundingBox();
  if (box === null) throw new Error("there is no line");
  await desk.page.mouse.move(box.x + box.width / 2, box.y + 200);
  await desk.page.mouse.down();
  for (let step = 1; step <= 40; step++) {
    await desk.page.mouse.move(box.x + 5 * step, box.y + 200);
    // The page has drawn it by then.
    await desk.page.evaluate(() => new Promise(requestAnimationFrame));
  }
  // The hand rests, for much longer than the app waits until a size has settled.
  await desk.page.waitForTimeout(600);
  expect(sizesOf(desk, "left")).toHaveLength(2);
  expect(sizesOf(desk, "right")).toHaveLength(1);
  await desk.page.mouse.up();
  await expect.poll(() => sizesOf(desk, "left").length).toBe(3);
  await expect.poll(() => sizesOf(desk, "right").length).toBe(2);
  expect(new Set(sizesOf(desk, "left")).size).toBe(3);

  // One that ends where it began changes no size, and nobody hears of it.
  await line.focus();
  await desk.press("ArrowLeft", "ArrowRight");
  // So does a move in the row, and one to a place of the same size.
  await desk.tab("Terminal 2").click();
  await desk.terminalBy("Meta+t");
  await desk.press("Alt+Shift+Meta+ArrowLeft");
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 3] Terminal 2`);
  // A move by keys to another pane is one change for whoever has another size.
  await desk.tab("Terminal 2").click();
  await desk.moveTo("Into the pane with Terminal 1");
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2] | [Terminal 3]`);
  await expect.poll(() => sizesOf(desk, "right").length).toBe(3);
  expect(sizesOf(desk, "left")).toHaveLength(3);
});

test("narrow_window_one_stack: one row for all, and the arrangement comes back", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+d");
  await desk.terminalBy("Meta+Shift+d");
  const wide = `[${SESSION}] | [Terminal 1] | [Terminal 2]`;
  await desk.shows(wide);
  const before = await desk.stored();
  await toSize(ws, 700, 600);
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);
  await expect(dividers(desk)).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
  await desk.press("Meta+d");
  // There is no beside, so it is one more tab, and it is seen.
  await desk.shows(`${SESSION} Terminal 1 Terminal 2 [Terminal 3]`);
  await desk.press("Meta+Alt+KeyM");
  await expect(desk.toast.last()).toContainText("Make the window wider");
  expect(await violations(desk.page)).toEqual([]);
  await toSize(ws, 1440, 900);
  await expect(desk.rows).toHaveCount(4);
  await atRest(desk.page);
  await desk.press("Meta+w");
  await desk.shows(wide);
  expect((await desk.stored()).layout).toEqual(before.layout);
});

test("webgl_limit_holds: twelve terminals side by side, and eight draw with WebGL", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const all: LayoutNode[] = [];
  for (let at = 1; at <= 12; at++)
    all.push(
      paneOf(
        tabOf(
          "terminal",
          await desk.spawn("/bin/sh", "-c", `echo is ${at}; cat`),
        ),
      ),
    );
  const pairs = (direction: "row" | "column", nodes: LayoutNode[]) => {
    const made: LayoutNode[] = [];
    for (let at = 0; at < nodes.length; at += 2) {
      const [a, b] = [nodes[at] as LayoutNode, nodes[at + 1]];
      made.push(b ? splitOf(direction, a, b) : a);
    }
    return made;
  };
  const threes = pairs("column", pairs("row", all));
  const [one, two] = pairs("row", threes) as [LayoutNode, LayoutNode];
  const chat = paneOf(tabOf("session", desk.session));
  await toSize(ws, 1900, 1100);
  await desk.arrange(splitOf("column", splitOf("row", one, two), chat, 0.9));
  await expect(desk.panels).toHaveCount(13);
  const drawnBy = () =>
    desk.page.evaluate(() =>
      [...document.querySelectorAll(".terminal-pane")].map((pane) =>
        [...pane.querySelectorAll("canvas")].some((it) =>
          it.getContext("webgl2"),
        )
          ? "webgl"
          : "elements",
      ),
    );
  await expect
    .poll(async () => (await drawnBy()).filter((it) => it === "webgl").length)
    .toBe(8);
  expect(await drawnBy()).toHaveLength(12);
  for (const at of [1, 8, 9, 12])
    await desk.reads(
      new RegExp(`^is ${at}$`, "m"),
      desk.terminal(`Terminal ${at}`),
    );
});

test("layout_restored_and_shared: two sessions, each as it was left", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+d");
  await desk.type("x=kept; clear");
  await desk.press("Meta+Alt+KeyR");
  await desk.type("server");
  const other = await desk.another("Receipts");
  await other.show();
  await other.shows("[Receipts, Session]");
  await other.terminalBy("Meta+Shift+d");
  await other.shows("[Receipts, Session] | [Terminal 2]");
  await other.press("Alt+Meta+ArrowUp");
  await other.press("Meta+Shift+d");
  await other.isReady();
  const first = `[${SESSION}] | [server, Terminal]`;
  const second = "[Receipts, Session] | [Terminal 3] | [Terminal 2]";
  await other.shows(second);
  await desk.show();
  await desk.shows(first);

  // The app is closed and opened, and the programs went on.
  const layouts = [await desk.stored(), await other.stored()];
  await ws.goober.close();
  await ws.launch();
  await desk.show();
  await desk.shows(first);
  await desk.tab("server").click();
  await desk.isReady();
  await desk.type("echo $x there");
  await desk.reads(/^kept there$/m);
  await other.show();
  await other.shows(second);
  expect([await desk.stored(), await other.stored()]).toEqual(layouts);
});

test("layout_restored_and_shared: what another window does shows here, and nothing is lost", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+d");
  await desk.type("cat");
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2]`);
  const { layout } = await desk.stored();
  if (!("split" in layout)) throw new Error("it was split");
  const { a, b } = layout.split;
  await desk.arrange(splitOf("column", b, a, 0.4));
  await desk.shows(`[Terminal 2] | ${SESSION} [Terminal 1]`);
  // Whoever is typing here goes on typing in the same terminal.
  await desk.type("still here");
  await desk.reads(/^still here\nstill here$/m, desk.terminal("Terminal 2"));

  // One opens a tab at the same moment as the other one arranges everything.
  const now = await desk.stored();
  if (!("split" in now.layout)) throw new Error("it was split");
  const back = splitOf("row", now.layout.split.b, now.layout.split.a);
  await Promise.all([desk.arrange(back), desk.press("Meta+t")]);
  await expect(desk.tabs).toHaveCount(4);
  await expect
    .poll(async () => (await desk.stored()).layout)
    .toMatchObject({ split: { direction: "row" } });
  await desk.shows(`${SESSION} [Terminal 1] | Terminal 2 [Terminal 3]`);
});

test("new_terminal_in_project_folder: where the project is, or where the engine says", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  await desk.type("basename $PWD");
  await desk.reads(/^shop$/m);
  await desk.terminalBy("Meta+d");
  await desk.type("basename $PWD");
  await desk.reads(/^shop$/m);

  // Without a project it is the home folder.
  await desk.page.evaluate(() => {
    location.hash = "#/terminals";
  });
  await desk.page.getByRole("button", { name: "Open a terminal" }).click();
  await desk.isReady();
  await desk.type("basename $PWD");
  await desk.reads(/^home$/m);
  await desk.shows("[Terminal 1]");
});

test("keys_only_to_focused_terminal: one of four hears what is typed and pasted", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const names = ["a", "b", "c", "d"];
  const keys = ["Meta+d", "Meta+Shift+d", "Meta+d", "Meta+Shift+d"] as const;
  for (const [at, key] of keys.entries()) {
    await desk.terminalBy(key);
    await desk.type(
      `clear; stty raw -echo; printf up; exec cat > ~/got-${names[at]}`,
    );
    await desk.reads(/^up/m);
  }
  const heard = () =>
    Promise.all(names.map((name) => got(ws.goober, `got-${name}`)));
  await desk.page.keyboard.type("dd");
  await expect.poll(heard).toEqual(["", "", "", "dd"]);

  // A click into another pane, anywhere in it, takes the keyboard there.
  await desk.terminal("Terminal 2").click();
  await desk.page.keyboard.type("bb");
  await paste(desk.page, "word");
  await expect.poll(heard).toEqual(["", "bbword", "", "dd"]);
  // Which one it is can be seen.
  await expect(desk.page.locator(".tab-bar[data-in-use]")).toContainText(
    "Terminal 2",
  );

  // By a key, to the pane on that side.
  await desk.press("Alt+Meta+ArrowUp");
  await desk.page.keyboard.type("a");
  await expect.poll(heard).toEqual(["a", "bbword", "", "dd"]);

  // What has several lines says where it goes, and goes there.
  await desk.terminal("Terminal 3").click();
  await desk.tab("Terminal 3").dblclick();
  await desk.type("server");
  await desk.terminal("server").click();
  await paste(desk.page, "one\ntwo");
  await expect(desk.dialog).toContainText("server");
  await desk.dialog.getByRole("button", { name: "Paste" }).click();
  await expect.poll(heard).toEqual(["a", "bbword", "one\rtwo", "dd"]);

  // Nobody gets what is typed while a tab has the keyboard.
  await expect(desk.dialog).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
  await desk.press("Meta+ArrowUp");
  await desk.page.keyboard.type("xyz");
  await desk.press("Enter");
  await desk.page.keyboard.type("!");
  await expect.poll(heard).toEqual(["a", "bbword", "one\rtwo!", "dd"]);

  // The search is over the terminals, and has the keyboard until it is closed.
  // No key arranges anything behind it.
  const panes = await desk.rows.count();
  await desk.press("Meta+k");
  const field = desk.page.getByRole("combobox", { name: "Search" });
  await expect(field).toBeFocused();
  await desk.page.keyboard.type("still");
  await expect(field).toHaveValue("still");
  await desk.press("Meta+t", "Meta+d");
  await expect(field).toBeFocused();
  await desk.press("Meta+k");
  await expect(field).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
  await desk.page.keyboard.type(":");
  await expect.poll(heard).toEqual(["a", "bbword", "one\rtwo!:", "dd"]);
  await expect(desk.rows).toHaveCount(panes);

  // A terminal that another window opens comes into view, and takes nothing.
  const fifth = await desk.spawn("/bin/sh", "-c", "echo up; exec cat");
  const { layout } = await desk.stored();
  await desk.arrange(
    splitOf("column", layout, paneOf(tabOf("terminal", fifth))),
  );
  await desk.reads(/^up/m, desk.terminal("Terminal 5"));
  await desk.page.keyboard.type("?");
  await expect.poll(heard).toEqual(["a", "bbword", "one\rtwo!:?", "dd"]);
});

test("ended_tab_start_another: after the engine was killed, in its place and only by a click", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+d");
  await desk.type("cd /private/tmp");
  await desk.press("Meta+Alt+KeyR");
  await desk.type("server");
  const picture = (over: string) =>
    `${SESSION} [Terminal 1${over}] | [server${over}, Terminal]`;
  await desk.shows(picture(""));
  await ws.goober.close();
  await ws.goober.stopEngine("SIGKILL");
  await ws.launch();
  await desk.show();
  await desk.shows(picture(", ended"));
  const counted = async () =>
    (await ws.call("terminal.list", {})).items.map(({ state }) => state);
  expect(await counted()).toEqual(["lost", "lost"]);

  const panel = desk.panels.filter({ hasText: "Start another here" }).last();
  await expect(panel).toContainText(
    "Goober's engine stopped, and what ran here ended with it.",
  );
  // Neither looking at it nor typing on starts anything.
  await desk.tab("server").click();
  await desk.press("a", "Enter");
  expect(await counted()).toEqual(["lost", "lost"]);
  await panel.getByRole("button", { name: "Start another here" }).click();
  await desk.shows(`${SESSION} [Terminal 1, ended] | [server, Terminal]`);
  await desk.isReady();
  await desk.type("pwd");
  // The folder that it was started in, which is the one of the project.
  await desk.reads(/\/shop$/m);
  expect((await counted()).sort()).toEqual(["lost", "lost", "running"]);

  // The other one keeps the name that Goober gave it.
  await desk.tab("Terminal 1").click();
  await desk.panels.getByRole("button", { name: "Start another here" }).click();
  await desk.shows(`${SESSION} [Terminal 1] | [server, Terminal]`);
});

test("running_elsewhere_menu: what has no tab here can be taken, and has one then", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const plus = desk.page.getByRole("button", { name: "New tab" }).first();
  const group = desk.menu.getByRole("group", {
    name: "Running elsewhere in this project",
  });
  await plus.click();
  await expect(desk.menu.getByRole("menuitem")).toContainText([
    "Terminal",
    "Claude Code",
    "Codex",
    "Plan",
  ]);
  await expect(desk.menu.getByRole("menuitem")).toHaveCount(4);
  await expect(group).toHaveCount(0);
  await desk.press("Escape");

  // One that nobody has a tab of, and one of another session.
  const loose = await desk.spawn("/bin/cat");
  await desk.spawn("/bin/cat");
  const run = await startRun(ws, desk.project);
  const other = await desk.another("Receipts");
  await other.arrange(
    splitOf(
      "row",
      paneOf(tabOf("session", other.session)),
      paneOf(tabOf("terminal", loose)),
    ),
  );
  await plus.click();
  await expect(group.getByRole("menuitem")).toHaveCount(2);
  await group.getByRole("menuitem", { name: TOOL }).click();
  await desk.shows(`${SESSION} [${TOOL}, Coding agent]`);
  expect(
    await ws.call("work_layout.find", { kind: "coding_run", ref: run.id }),
  ).toEqual({
    place: desk.place,
  });

  // It was taken somewhere else after the menu was opened. The engine names no
  // place, and the app asks for it.
  await plus.click();
  await expect(group.getByRole("menuitem")).toHaveCount(1);
  const name = await group.getByRole("menuitem").innerText();
  const [{ ref } = { ref: "" }] = await ws.call("work_layout.elsewhere", {
    project_id: desk.project,
  });
  const { layout, version } = await other.stored();
  const [stack] = "split" in layout ? [layout.split.b] : [layout];
  if (!stack || !("stack" in stack)) throw new Error("it was split once");
  await ws.call("work_layout.take", {
    kind: "terminal",
    ref,
    place: other.place,
    stack: stack.stack.id,
    base_version: version,
  });
  await group.getByRole("menuitem").click();
  await expect(desk.toast.last()).toHaveText(
    new RegExp(
      `${name}.* is open in .*Receipts.*Go there, or close its tab there first\\.`,
    ),
  );
  await expect(desk.tabs).toHaveCount(2);
});

test("running_elsewhere_menu: a session that was only begun goes by its words, also once it is closed", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  // It gets no title from anybody.
  const { id } = await ws.call("session.create", { project_id: desk.project });
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Ask the bank."] }]);
  const text = "Why do cards fail?";
  await ws.call("session.send_message", { session_id: id, text });
  await ws.quiet(id);
  const begun = new Desk(ws, desk.project, id);
  await begun.show();

  // Whoever closes it is told of what runs there, and of nothing otherwise.
  const about = page.getByText("Takes it out of the sidebar");
  const goesOn = /What runs in it goes on, and is under \+/;
  await ws.open("projects", "session", id, "settings");
  await expect(about).toBeVisible();
  await expect(about).not.toHaveText(goesOn);
  await begun.show();
  await begun.terminalBy("Meta+t");
  await ws.open("projects", "session", id, "settings");
  await expect(about).toHaveText(goesOn);
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect(page.getByText("(closed)")).toBeVisible();

  await desk.show();
  await page.getByRole("button", { name: "New tab" }).first().click();
  const running = desk.menu.getByRole("menuitem", { name: /from/ });
  await expect(running).toHaveText(/^Terminal 1 from .*Why do cards fail\?/);
  await running.click();
  await desk.shows(`${SESSION} [Terminal 1]`);
  await desk.isReady();
});

test("workarea_a11y_tokens: Tab goes from each row to what is below it, and then on", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+d");
  await desk.terminalBy("Meta+Shift+d");
  await desk.shows(`[${SESSION}] | [Terminal 1] | [Terminal 2]`);
  // The panes were made in another order than they are seen in.
  await desk.moveTo("To the left of Payment step");
  await desk.shows(`[Terminal 2] | [${SESSION}] | [Terminal 1]`);
  const at = () =>
    desk.page.evaluate(() => {
      const it = document.activeElement;
      const rows = [...document.querySelectorAll(".work-row")];
      const row = it?.closest(".work-row");
      if (row) return `row ${rows.indexOf(row) + 1}`;
      const panel = it?.closest('[role="tabpanel"]');
      const tab = document.querySelector(`[aria-controls="${panel?.id}"]`);
      if (tab) return `panel ${rows.findIndex((it) => it.contains(tab)) + 1}`;
      return it?.getAttribute("role") ?? "outside";
    });
  /**
   * A terminal shows it with its cursor, and everything else with a ring. That
   * of the message is around the whole box.
   */
  const isSeen = () =>
    desk.page.evaluate(() => {
      const it = document.activeElement as HTMLElement;
      const shows = it.closest(".talk-end:has(textarea:focus)") ?? it;
      const { outlineStyle, outlineWidth } = getComputedStyle(shows);
      const hasRing = outlineStyle !== "none" && outlineWidth !== "0px";
      return hasRing || it.matches(".xterm-helper-textarea");
    });
  /** From this tab on, until a terminal has the keyboard, which keeps Tab. */
  const walk = async (from: string) => {
    await desk.tab(from).focus();
    const seen = [await at()];
    while (seen.length < 6 && (await desk.inUse.count()) === 0) {
      await desk.press("Tab");
      const now = await at();
      expect(await isSeen(), now).toBe(true);
      if (seen.at(-1) !== now) seen.push(now);
    }
    return seen;
  };
  expect(await walk("Terminal 2")).toEqual(["row 1", "panel 1"]);
  expect(await walk(SESSION)).toEqual([
    ...["row 2", "panel 2", "row 3", "panel 3"],
  ]);

  expect(await violations(desk.page)).toEqual([]);
  for (const [key, value] of [
    ["look.palette", "paper"],
    ["look.size", 22],
    ["look.space", "roomy"],
    ["look.palette", "high_contrast"],
  ] as const) {
    await ws.call("settings.set", { key, value });
    await desk.page.waitForFunction(
      ([key, value]) =>
        key !== "look.palette" ||
        document.documentElement.dataset.palette === value,
      [key, value] as const,
    );
    expect(await violations(desk.page), `${key} ${value}`).toEqual([]);
  }
});

/** What each tab of the only row shows, from the left. */
const rowOf = (desk: Desk) =>
  desk.page.evaluate(() => {
    const bar = document.querySelector(".tab-bar") as HTMLElement;
    const tabs = [...bar.querySelectorAll<HTMLElement>(".tab")];
    const boxes = tabs.map((tab) => tab.getBoundingClientRect());
    return {
      tabs: tabs.map((tab, at) => {
        const name = tab.querySelector<HTMLElement>(".tab-name");
        const { width = 0 } = boxes[at] ?? {};
        const text = name?.textContent ?? "";
        const isCut = name !== null && name.scrollWidth > name.clientWidth;
        return `${Math.round(width)} ${text}${isCut ? "..." : ""}`;
      }),
      icons: tabs.filter((tab) => tab.querySelector(".kind-icon")).length,
      more: bar.querySelector(".tab-more")?.textContent ?? "",
      overlap: boxes.some(
        (box, at) => at > 0 && box.x < (boxes[at - 1]?.right ?? 0) - 1,
      ),
      isOver: bar.scrollWidth > bar.clientWidth,
    };
  });

test("tab_row_overflow: names go one by one, icons stay, and a width always looks the same", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const tabs = [tabOf("session", desk.session)];
  for (let at = 1; at <= 13; at++) {
    const ref = await desk.spawn("/bin/cat");
    await ws.call("terminal.rename", { id: ref, name: `watch part ${at}` });
    tabs.push(tabOf("terminal", ref));
  }
  await toSize(ws, 1440, 900);
  await desk.arrange(paneOf(...tabs));
  await expect(desk.tabs).toHaveCount(14);
  // The one in front and those used last keep their names.
  await desk.tab("watch part 9").click();
  await desk.tab("watch part 2,").click();
  await desk.tab(SESSION).click();
  const seen = new Map<number, unknown>();
  for (const width of [1440, 1100, 860, 520, 1100, 520, 1440, 860]) {
    await toSize(ws, width, 800);
    // Two frames later the row knows how wide it is.
    await desk.page.evaluate(
      () =>
        new Promise((done) =>
          requestAnimationFrame(() => requestAnimationFrame(done)),
        ),
    );
    const row = await rowOf(desk);
    expect(row).toMatchObject({ overlap: false, isOver: false });
    expect(row.icons).toBe(row.tabs.length);
    if (seen.has(width)) expect(row, `${width}`).toEqual(seen.get(width));
    else seen.set(width, row);
    const named = row.tabs.filter((tab) => /\p{L}/u.test(tab));
    expect(named[0]).toMatch(/Payment/);
    if (width > 1000) {
      expect(row.tabs).toHaveLength(14);
      expect(row.more).toBe("");
      expect(named.length).toBeLessThan(14);
      expect(named.join()).toMatch(/watch part 2(?!\d)/);
    } else {
      // Not even the icons have room. Those used last are still there.
      expect(row.more).toMatch(/^\d+ more$/);
      await expect(desk.tab("watch part 9")).toHaveCount(1);
    }
  }

  // What is not in the row is in the list, which has all of them.
  await toSize(ws, 520, 800);
  const { more } = await rowOf(desk);
  await desk.page.getByRole("button", { name: /more tabs/ }).click();
  await expect(desk.menu.getByRole("menuitem")).toHaveCount(14);
  const [first] = more.split(" ");
  expect(Number(first)).toBeGreaterThan(0);
  await desk.menu.getByRole("menuitem", { name: "watch part 13" }).click();
  await expect(desk.tab("watch part 13")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(await violations(desk.page)).toEqual([]);
});

test("narrow_pane_keeps_buttons: four panes side by side, each still has its menu", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const term = async (name?: string) => {
    const ref = await desk.spawn("/bin/cat");
    if (name) await ws.call("terminal.rename", { id: ref, name });
    return tabOf("terminal", ref);
  };
  const side = async (name: string) =>
    paneOf(await term(name), await term(), await term());
  const first = paneOf(await term("First"), tabOf("session", desk.session));
  await desk.arrange(
    splitOf(
      "row",
      splitOf("row", first, await side("Server")),
      splitOf("row", await side("Logs"), paneOf(await term())),
    ),
  );
  await toSize(ws, 980, 700);
  await expect(desk.rows).toHaveCount(4);

  const row = desk.rows.nth(1);
  const inside = async (name: string) => {
    const [pane, it] = await Promise.all([
      row.boundingBox(),
      row.getByRole("button", { name }).boundingBox(),
    ]);
    if (pane === null || it === null) throw new Error("it is not there");
    return it.x > pane.x && it.x + it.width <= pane.x + pane.width;
  };
  await desk.tab("Server").click();
  for (const name of ["2 more tabs", "New tab", "More for this tab"])
    expect(await inside(name)).toBe(true);
  await expect(row.locator(".tab-more")).toHaveText("+2");

  // There is room to write a name, and what made way for it comes back.
  await desk.choose("Rename");
  const field = row.getByRole("textbox", { name: "Name for this tab" });
  await expect(field).toBeFocused();
  expect((await field.boundingBox())?.width).toBeGreaterThan(90);
  await page.keyboard.type("Proxy");
  await desk.press("Enter");
  await expect(row.getByRole("tab")).toHaveAccessibleName("Proxy, Terminal");
  await expect(desk.inUse).toHaveCount(0);
  await expect(row.locator(".tab-more")).toHaveText("+2");
  expect(await violations(page)).toEqual([]);
});

test("plan_drop_pure: whatever comes of a move, the real engine takes it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { session: session_id, project } = desk;
  const { workspace } = await ws.call("project.get", { id: project });
  const folder = await ws.folder("shop");
  const tabs = [tabOf("session", session_id), tabOf("plan", session_id)];
  for (let at = 0; at < 10; at++)
    tabs.push(tabOf("terminal", await desk.spawn("/bin/cat")));
  await ws.scripted(async (engine) => {
    for (let at = 0; at < 12; at++) {
      const path = `page ${at}.txt`;
      await writeFile(join(folder, path), "one\n");
      const file = await engine.call("work_layout.file_ref", {
        session_id,
        folder_id: workspace?.id,
        path,
      });
      const flags = { folder: `${workspace?.id}`, preview: at === 0 };
      const all = { ...flags, view: "whole" } as LayoutTab["flags"];
      tabs.push(tabOf("file", `${file.ref}`, all));
    }

    const kinds = new Map<string, number>();
    const [random, id] = [seeded(17), counted("02")];
    let version = (await desk.stored()).version;
    const set = async (layout: LayoutNode) => {
      const params = { place: desk.place, layout, base_version: version };
      const now = await engine.call("work_layout.set", params);
      version = now.version as number;
    };
    for (let count = 0; count < 200; count++) {
      const [session, ...others] = tabs;
      const some = others.filter(() => random() < 0.6);
      let layout = anyLayout([session as LayoutTab, ...some], random, id);
      await set(layout);
      // A chain of moves, each from what came of the one before it.
      for (let step = 0; step < 6; step++) {
        const moves = [...everyMove(layout, countedIds(id))];
        for (let tries = 0; tries < 20; tries++) {
          const move = moves[Math.floor(random() * moves.length)] as Move;
          const plan = planDrop(layout, move);
          if (plan === undefined || "refused" in plan) continue;
          layout = plan.layout;
          await set(layout);
          const kind = `${"tab" in move.what ? "tab" : "pane"} ${move.to.at}`;
          kinds.set(kind, (kinds.get(kind) ?? 0) + 1);
          break;
        }
      }
    }
    // None of the ways to move is left out.
    expect([...kinds.keys()].sort()).toEqual(
      ["pane", "tab"].flatMap((what) =>
        ["edge", "middle", "outside", "tab"].map((at) => `${what} ${at}`),
      ),
    );
  });
});
