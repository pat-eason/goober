// Closing terminals and what the next ones are called, with real shells. A shell
// that waits for a command goes without a question. Everything else is asked
// about, and nothing of it is lost by asking.

import { existsSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { CHANNEL } from "../src/preload/api.ts";
import type { KnownMethod } from "../src/preload/calls.ts";
import { Desk } from "./desk.ts";
import { type Goober, STAND_INS, TEST_ENGINE } from "./goober.ts";
import {
  atRest,
  call,
  dialog,
  field,
  openShell,
  quietShell,
  shows,
  states,
  tabs,
} from "./terminals.ts";
import { expect, test, violations } from "./workspace.ts";

async function launch(goober: Goober): Promise<Page> {
  const env = { SHELL: "/bin/zsh" };
  const page = await goober.launch({ engine: TEST_ENGINE, env });
  await goober.connected();
  await page.evaluate(() => {
    location.hash = "#/terminals";
    // Also those that are gone again before anybody could look.
    const asked = { times: 0 };
    Object.assign(window, { asked });
    const show = HTMLDialogElement.prototype.showModal;
    HTMLDialogElement.prototype.showModal = function () {
      asked.times += 1;
      show.call(this);
    };
  });
  return page;
}

async function start(goober: Goober): Promise<Page> {
  await quietShell(goober);
  return launch(goober);
}

const questions = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { asked: { times: number } }).asked.times,
  );

const named = (...numbers: number[]) => numbers.map((it) => `Terminal ${it}`);

const BUSY =
  "Something is still running in it. That usually ends too, and what is on its screen is gone.";
const UNKNOWN =
  "Whatever runs in it ends too, and what is on its screen is gone. Goober can't see whether that would lose something.";

test("quiet_idle_shell_closes_at_once: with the mouse, by a key and in the row of tabs", async ({
  goober,
}) => {
  const page = await start(goober);
  for (let count = 0; count < 5; count++) await openShell(page);
  await expect(tabs(page)).toHaveText(named(1, 2, 3, 4, 5));
  // What was done in it before is over.
  await page.keyboard.type("echo do''ne\n");
  await shows(page, /^done$/m);
  await atRest(page);

  await page.locator(".tab-close").click();
  await expect(tabs(page)).toHaveText(named(1, 2, 3, 4));
  await atRest(page);
  await page.keyboard.press("Meta+w");
  await expect(tabs(page)).toHaveText(named(1, 2, 3));
  // Whoever closed it by a key is where the next one can go on.
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Meta+ArrowUp");
  await expect(tabs(page).last()).toBeFocused();
  await atRest(page);
  await page.keyboard.press("Delete");
  await expect(tabs(page)).toHaveText(named(1, 2));
  await expect(tabs(page).last()).toBeFocused();
  expect(await questions(page)).toBe(0);
  const ended = ["exited", "exited", "exited", "running", "running"];
  await expect.poll(async () => (await states(page)).sort()).toEqual(ended);

  // The numbers of those are free, and the smallest is the next one.
  await openShell(page);
  await expect(tabs(page)).toHaveText(named(1, 2, 3));
  await tabs(page).first().click();
  await atRest(page);
  await page.locator(".tab-close").click();
  await expect(tabs(page)).toHaveText(named(2, 3));
  await openShell(page);
  // It is beside the one that was in front, like every new one.
  await expect(tabs(page).filter({ hasText: "Terminal 1" })).toHaveCount(1);
  await openShell(page);
  await expect(tabs(page).filter({ hasText: "Terminal 4" })).toHaveCount(1);
  expect(await questions(page)).toBe(0);
});

test("quiet_busy_cases: whatever still runs is asked about, and goes on", async ({
  goober,
}) => {
  const page = await start(goober);
  await writeFile(
    join(goober.dir, "home/full.pl"),
    `$| = 1; system "stty raw -echo"; print "\\e[?1049h\\e[Hfull"; sleep 100;`,
  );
  let count = 0;
  for (const [line, sign, key] of [
    ["sleep 100 &", /^\[1\] \d+$/m],
    ["sh -c 'echo u''p; exec sleep 100'", /^up$/m, "Control+z"],
    ["sh -c 'echo u''p; exec sleep 100'", /^up$/m],
    ["perl ~/full.pl", /^full/],
    ["PS1='inner> ' bash --norc --noprofile", /^inner>/m],
  ] as const) {
    count += 1;
    await openShell(page);
    await page.keyboard.type(`${line}\n`);
    await shows(page, sign);
    if (key !== undefined) {
      await page.keyboard.press(key);
      await shows(page, /suspended/);
    }
    await page.keyboard.press("Meta+w");
    await expect(dialog(page).getByRole("heading")).toHaveText(
      `End "\u{2068}Terminal ${count}\u{2069}"?`,
    );
    await expect(dialog(page).getByRole("paragraph")).toHaveText(BUSY);
    if (count === 1) expect(await violations(page)).toEqual([]);
    // Return, pressed out of habit, ends nothing. The keyboard is back in it.
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toHaveCount(0);
    await expect(field(page)).toBeFocused();
  }
  expect(await states(page)).toEqual(Array(count).fill("running"));

  // The user's word is enough for each of them.
  while (count > 0) {
    await page.keyboard.press("Meta+w");
    await dialog(page).getByRole("button", { name: "End it" }).click();
    count -= 1;
    await expect(tabs(page)).toHaveCount(count);
    await expect(dialog(page)).toHaveCount(0);
  }
  const over = () => states(page).then((all) => all.includes("running"));
  await expect.poll(over).toBe(false);
});

test("quiet_unknown_still_asks: half a command at the prompt is not thrown away", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await page.keyboard.type("echo half");
  await shows(page, /echo half$/m);
  await page.keyboard.press("Meta+w");
  await expect(dialog(page).getByRole("paragraph")).toHaveText(UNKNOWN);
  await page.keyboard.press("Escape");
  await expect(field(page)).toBeFocused();
  await page.keyboard.type(" and half\n");
  await shows(page, /^half and half$/m);
  // It was sent, so there is nothing at the prompt any more.
  await atRest(page);
  const before = await questions(page);
  await page.keyboard.press("Meta+w");
  await expect(tabs(page)).toHaveCount(0);
  expect(await questions(page)).toBe(before);
});

test("quiet_nothing_lost_in_between: a command that was just sent is not ended", async ({
  goober,
}) => {
  const page = await start(goober);
  for (let round = 0; round < 4; round++) {
    await openShell(page);
    // The key comes before the shell can have started anything.
    await page.keyboard.type(`touch ~/made-${round}; sleep 100\n`);
    await page.keyboard.press("Meta+w");
    await expect(dialog(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    const made = join(goober.dir, `home/made-${round}`);
    await expect.poll(() => existsSync(made)).toBe(true);
  }
  expect(await states(page)).toEqual(Array(4).fill("running"));
});

test("number_stable: the same after the app and the engine were started again", async ({
  goober,
}) => {
  let page = await start(goober);
  for (let count = 0; count < 4; count++) await openShell(page);
  await tabs(page).nth(2).dblclick();
  await page.keyboard.type("server\n");
  await tabs(page).first().click();
  await atRest(page);
  await page.keyboard.press("Meta+w");
  const names = ["Terminal 2", "server", "Terminal 4"];
  await expect(tabs(page)).toHaveText(names);
  const numbers = async () => {
    const { items } = await call<{ items: { number: number }[] }>(
      page,
      "terminal.list",
    );
    return items.map(({ number }) => number).sort();
  };
  expect(await numbers()).toEqual([1, 2, 3, 4]);

  await goober.close();
  page = await launch(goober);
  await expect(tabs(page)).toHaveText(names);
  await goober.close();
  await goober.stopEngine();
  page = await launch(goober);
  // They have ended with their engine, and are called what they were.
  await expect(tabs(page)).toHaveText(names.map((name) => `${name}ended`));
  expect(await numbers()).toEqual([1, 2, 3, 4]);
  await tabs(page).last().click();
  await page.getByRole("button", { name: "Start another here" }).click();
  await expect(tabs(page).last()).toHaveText("Terminal 4");
  // What is still to be seen keeps its number, and the first one is free.
  await openShell(page);
  await openShell(page);
  await expect(tabs(page)).toHaveText([
    "Terminal 2ended",
    "serverended",
    "Terminal 4",
    "Terminal 1",
    "Terminal 5",
  ]);
});

// The keyboard ------------------------------------------------------------------------

type Handler = (event: unknown, method: string, params: object) => unknown;

/**
 * The engine does what these calls ask for, and the app hears of it only when it
 * is let through. So a test can do what a user does in between.
 */
async function holdBack({ app, page }: Goober, ...methods: KnownMethod[]) {
  await app.evaluate(
    ({ ipcMain }, [channel, methods]) => {
      // Electron offers no way to put something in front of a handler.
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel);
      if (real === undefined) throw new Error("nobody answers the page");
      const waiting: (() => void)[] = [];
      all.set(channel, async (event, method, params) => {
        const answer = await real(event, method, params);
        if (methods.includes(method))
          await new Promise<void>((pass) => waiting.push(pass));
        return answer;
      });
      const letThrough = () => {
        all.set(channel, real);
        for (const pass of waiting) pass();
      };
      Object.assign(globalThis, { held: { waiting, letThrough } });
    },
    [CHANNEL.invoke, methods as string[]] as const,
  );
  type Held = { held: { waiting: unknown[]; letThrough: () => void } };
  return {
    /** Resolves once the engine has done so many of them. */
    async isHeld(count = 1): Promise<void> {
      const waiting = () =>
        app.evaluate(() => (globalThis as unknown as Held).held.waiting.length);
      await expect.poll(waiting).toBe(count);
    },
    letThrough: () =>
      app.evaluate(() => (globalThis as unknown as Held).held.letThrough()),
    /** The app has heard of all of it, and has drawn what came of it. */
    async isOver(): Promise<void> {
      await page.evaluate(async () => {
        await window.goober.invoke("engine.ping");
        await new Promise(requestAnimationFrame);
        await new Promise(requestAnimationFrame);
      });
    },
  };
}

const CHAT = "Payment step, Session";

test("keyboard_stays: whoever goes on elsewhere while a tab closes is left there", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  // An app that has something to write into beside the terminals.
  await ws.goober.close();
  const env = { SHELL: "/bin/zsh" };
  await ws.goober.launch({ app: STAND_INS, engine: TEST_ENGINE, env });
  await ws.goober.connected();
  await desk.show();
  const { page } = desk;
  const { workspace } = await ws.call("project.get", { id: desk.project });
  const path = "page.txt";
  await writeFile(join(await ws.folder("shop"), path), "one\n");
  const folder = workspace?.id as string;
  const { ref } = await ws.scripted((engine) =>
    engine.call("work_layout.file_ref", {
      session_id: desk.session,
      folder_id: folder,
      path,
    }),
  );
  await page.evaluate(
    ([ref, folder]) => {
      type Open = (...all: unknown[]) => Promise<void>;
      const { standIns } = window as unknown as { standIns: { openTab: Open } };
      const flags = { folder, preview: false, view: "whole" };
      return standIns.openTab("file", ref, "pane_in_use", { flags });
    },
    [ref as string, folder] as const,
  );
  const file = page.getByRole("textbox", { name: "A file" });
  await expect(file).toBeFocused();
  await desk.terminalBy("Meta+d");
  for (let count = 0; count < 3; count++) await desk.terminalBy("Meta+t");
  const left = `${CHAT} [A file, File] |`;
  await desk.shows(`${left} Terminal 1 Terminal 2 Terminal 3 [Terminal 4]`);

  // The shell has ended, and the app doesn't know it yet.
  await atRest(page);
  let slow = await holdBack(ws.goober, "terminal.close");
  await desk.press("Meta+w");
  await slow.isHeld();
  await expect(desk.inUse).toHaveCount(1);
  await file.click();
  await page.keyboard.type("One ");
  await slow.letThrough();
  await desk.shows(`${left} Terminal 1 Terminal 2 [Terminal 3]`);
  await slow.isOver();
  await page.keyboard.type("two");
  await expect(file).toHaveValue("One two");

  // The tab is gone, and the engine hasn't said yet that it has stored that.
  await desk.tab("Terminal 3").click();
  await desk.press("Meta+ArrowUp");
  await expect(desk.tab("Terminal 3")).toBeFocused();
  await atRest(page);
  slow = await holdBack(ws.goober, "work_layout.set");
  await desk.press("Delete");
  await desk.shows(`${left} Terminal 1 [Terminal 2]`);
  await slow.isHeld();
  await file.click();
  await page.keyboard.press("End");
  await page.keyboard.type(" three");
  await slow.letThrough();
  await slow.isOver();
  await page.keyboard.type(" four");
  await expect(file).toHaveValue("One two three four");

  // A name that is being typed is in the same row of tabs.
  await desk.terminal("Terminal 2").click();
  await atRest(page);
  slow = await holdBack(ws.goober, "terminal.close");
  await desk.press("Meta+w");
  await slow.isHeld();
  await desk.tab("Terminal 1").dblclick();
  await page.keyboard.type("ser");
  await slow.letThrough();
  await expect(desk.tab("Terminal 2")).toHaveCount(0);
  await slow.isOver();
  await page.keyboard.type("ver\n");
  await desk.shows(`${left} [server, Terminal]`);
});

test("keyboard_stays: whoever stays goes on in the next terminal, also after two quick keys", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+d");
  for (let count = 0; count < 4; count++) await desk.terminalBy("Meta+t");
  const row = (...names: string[]) =>
    desk.shows(`[${CHAT}] | ${names.join(" ")}`);
  await row(
    "Terminal 1",
    "Terminal 2",
    "Terminal 3",
    "Terminal 4",
    "[Terminal 5]",
  );

  // The second key means the same tab as long as that is there.
  await atRest(desk.page);
  let slow = await holdBack(ws.goober, "terminal.close");
  await desk.press("Meta+w", "Meta+w");
  await slow.isHeld();
  await slow.letThrough();
  await row("Terminal 1", "Terminal 2", "Terminal 3", "[Terminal 4]");
  await slow.isOver();
  await expect(desk.terminal("Terminal 4").and(desk.inUse)).toHaveCount(1);

  // And the next one when it is gone, before the engine has stored anything.
  await atRest(desk.page);
  slow = await holdBack(ws.goober, "work_layout.set");
  await desk.press("Meta+w");
  await row("Terminal 1", "Terminal 2", "[Terminal 3]");
  await expect(desk.terminal("Terminal 3").and(desk.inUse)).toHaveCount(1);
  await atRest(desk.page);
  await desk.press("Meta+w");
  await row("Terminal 1", "[Terminal 2]");
  await expect(desk.terminal("Terminal 2").and(desk.inUse)).toHaveCount(1);
  await slow.letThrough();
  await slow.isOver();
  await expect(desk.terminal("Terminal 2").and(desk.inUse)).toHaveCount(1);
  await desk.type("echo go''es on");
  await desk.reads(/^goes on$/m);
});
