// Terminals as the user has them: in tabs, with a real shell in the real engine.
// What the pane does inside is in terminal-pane.spec.ts.

import { readFile, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import type { Method, Outcome, Terminal, Versioned } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { EngineClient } from "../../scripts/lib/engine-client.ts";
import { tempDir } from "../src/main/engine/testing/stub-engine.ts";
import { expect, type Goober, TEST_ENGINE, test } from "./goober.ts";
import { expectReachable, violations } from "./workspace.ts";

/** Nobody's own start-up files are run. The prompt is short and always there. */
async function start(goober: Goober, engine = TEST_ENGINE): Promise<Page> {
  for (const name of [".zshenv", ".zprofile", ".zlogin"])
    await writeFile(join(goober.dir, "home", name), "");
  await writeFile(join(goober.dir, "home/.zshrc"), "PS1='ready> '\n");
  return launch(goober, engine);
}

async function launch(goober: Goober, engine = TEST_ENGINE): Promise<Page> {
  const page = await goober.launch({ engine, env: { SHELL: "/bin/zsh" } });
  await goober.connected();
  await goTo(page, "#/terminals");
  return page;
}

const goTo = (page: Page, hash: string) =>
  page.evaluate((hash) => {
    location.hash = hash;
  }, hash);

async function call<T>(
  page: Page,
  method: Method,
  params: object = {},
): Promise<T> {
  const outcome: Outcome = await page.evaluate(
    ([method, params]) => window.goober.invoke(method, params),
    [method, params] as const,
  );
  if ("error" in outcome) throw new Error(`${method}: ${outcome.error.code}`);
  return outcome.result as T;
}

const tabs = (page: Page) => page.getByRole("tab");
const pane = (page: Page) => page.locator(".terminal-pane:visible");
const note = (page: Page) => pane(page).locator(".terminal-note");
const field = (page: Page) => pane(page).locator(".xterm-helper-textarea");
/** It is in the page only while it asks something. */
const dialog = (page: Page) => page.locator("dialog");

/** What a screen reader finds on the screen of the terminal that is shown. */
async function screen(page: Page): Promise<string> {
  const rows = pane(page).locator(".xterm-accessibility-tree > div");
  if ((await rows.count()) === 0) {
    const aloud = pane(page).getByRole("button", { name: /screen reader/ });
    if ((await aloud.getAttribute("aria-pressed")) === "true") return "";
    const before = await page.evaluateHandle(() => document.activeElement);
    await aloud.focus();
    await page.keyboard.press("Enter");
    await before.evaluate((element) => (element as HTMLElement).focus());
  }
  const texts = await rows.allTextContents();
  return texts
    .map((text) => text.replaceAll("\u{a0}", " ").trimEnd())
    .join("\n");
}

const shows = (page: Page, text: string | RegExp) =>
  expect.poll(() => screen(page)).toMatch(text);

async function openShell(page: Page): Promise<void> {
  const before = await tabs(page).count();
  await page.locator(".tab-open").click();
  await expect(tabs(page)).toHaveCount(before + 1);
  await expect(field(page)).toBeFocused();
  await shows(page, /ready>/);
}

/** A program of its own, which the app finds because the engine says so. */
async function run(page: Page, line: string): Promise<string> {
  const before = await tabs(page).count();
  const argv = ["/bin/sh", "-c", line];
  const params = { argv, cols: 80, rows: 24 };
  const made = await call<Versioned<Terminal>>(page, "terminal.spawn", params);
  await expect(tabs(page)).toHaveCount(before + 1);
  await tabs(page).last().click();
  await expect(field(page)).toBeFocused();
  return made.value.id;
}

/** Writes what comes into the file `got`, byte for byte. */
const RECORDER = `stty raw -echo; printf up; exec cat > "$HOME/got"`;
const got = (goober: Goober) =>
  readFile(join(goober.dir, "home/got"), "utf8").catch(() => "");

const paste = (page: Page, text: string) =>
  page.evaluate((text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    document.activeElement?.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData,
        bubbles: true,
        cancelable: true,
      }),
    );
  }, text);

const states = async (page: Page) =>
  (await call<{ items: Terminal[] }>(page, "terminal.list")).items.map(
    ({ state }) => state,
  );

test("open a shell, type in it, and find it again", async ({ goober }) => {
  let page = await start(goober);
  await expect(page.getByText("No terminal is open here")).toBeVisible();
  await page.getByRole("button", { name: "Open a terminal" }).last().click();
  await expect(field(page)).toBeFocused();
  await expect(tabs(page)).toHaveText(["Shell 1"]);
  await page.keyboard.type("echo h''i\n");
  await shows(page, /^hi$/m);

  // Another one, and back. Both stay as they are.
  await openShell(page);
  await page.keyboard.type("echo sec''ond\n");
  await shows(page, /^second$/m);
  await expect(tabs(page)).toHaveText(["Shell 1", "Shell 2"]);
  await expect(page.locator(".terminal-pane canvas").first()).toBeAttached();
  await tabs(page).first().click();
  await shows(page, /^hi$/m);
  const before = await screen(page);
  // Only the one that is seen has canvases to draw on.
  const contexts = await page.evaluate(() =>
    [...document.querySelectorAll(".terminal-pane")].map(
      (pane) =>
        [...pane.querySelectorAll("canvas")].filter((canvas) =>
          canvas.getContext("webgl2"),
        ).length,
    ),
  );
  expect(contexts).toEqual([1, 0]);

  // Going to another screen and back loses nothing.
  await goTo(page, "#/projects");
  await expect(tabs(page)).toHaveCount(0);
  await goTo(page, "#/terminals");
  await shows(page, /^hi$/m);
  expect(await screen(page)).toBe(before);

  await page.reload();
  await shows(page, /^hi$/m);
  expect(await screen(page)).toBe(before);

  // Closing the window ends nothing, and neither does quitting.
  const windows = () =>
    goober.app.evaluate(({ BrowserWindow }) => {
      const all = BrowserWindow.getAllWindows();
      for (const window of all) window.close();
      return all.length;
    });
  await windows();
  await expect.poll(windows).toBe(0);
  await goober.close();
  page = await launch(goober);
  expect(await states(page)).toEqual(["running", "running"]);
  await expect(tabs(page)).toHaveText(["Shell 1", "Shell 2"]);
  await tabs(page).first().click();
  await shows(page, /^hi$/m);
  expect(await screen(page)).toBe(before);
});

test("closing asks while something runs, and not afterwards", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await openShell(page);
  await page.locator(".tab-close").last().click();
  await expect(dialog(page)).toContainText("End Shell 2?");
  // Return, pressed out of habit, ends nothing.
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  expect(await states(page)).toEqual(["running", "running"]);

  await page.locator(".tab-close").last().click();
  await dialog(page).getByRole("button", { name: "End it" }).click();
  await expect(tabs(page)).toHaveText(["Shell 1"]);
  await expect.poll(() => states(page)).toContain("exited");

  // One that has ended has nothing to lose.
  await tabs(page).click();
  await page.keyboard.type("exit 3\n");
  await expect(note(page)).toContainText("Ended with exit status 3.");
  await expect(tabs(page)).toHaveText(["Shell 1ended"]);
  await note(page).getByRole("button", { name: "Close" }).click();
  await expect(tabs(page)).toHaveCount(0);
  await expect(page.getByText("No terminal is open here")).toBeVisible();
});

test("finished_but_paused_shown: the rest of the output is offered", async ({
  goober,
}) => {
  const page = await start(goober);
  const gate = join(goober.dir, "home/go");
  await run(
    page,
    `printf first; while [ ! -e "$HOME/go" ]; do sleep 0.1; done; printf ' and last'`,
  );
  await shows(page, /^first$/m);
  await page.keyboard.press("Control+s");
  await writeFile(gate, "");
  await expect(note(page)).toContainText("The program has finished.");
  expect(await screen(page)).not.toContain("and last");
  await expect(note(page).getByRole("button")).toHaveText([
    "Show the rest",
    "Close",
  ]);
  await note(page).getByRole("button", { name: "Show the rest" }).click();
  await shows(page, /^first and last$/m);
  await expect(note(page)).toHaveText(/^Ended\./);

  // Or it can be closed, with what nobody has seen.
  await rm(gate);
  await run(page, `while [ ! -e "$HOME/go" ]; do sleep 0.1; done; printf x`);
  await page.keyboard.press("Control+s");
  await writeFile(gate, "");
  await expect(note(page)).toContainText("The program has finished.");
  await note(page).getByRole("button", { name: "Close" }).click();
  await dialog(page).getByRole("button", { name: "End it" }).click();
  await expect(tabs(page)).toHaveCount(1);
});

test("attach_after_reconnect: an engine that ended takes its shells with it", async ({
  goober,
}) => {
  // An engine that can be kept from starting again.
  const engine = await goober.program(
    `[ -e "$HOME/no" ] && exit 1\nexec '${TEST_ENGINE}' "$@"`,
  );
  const page = await start(goober, engine);
  await openShell(page);
  await page.keyboard.type("echo kept\n");
  await shows(page, /^kept$/m);
  await writeFile(join(goober.dir, "home/no"), "");
  await goober.stopEngine("SIGKILL");
  await expect(note(page)).toContainText("isn't connected to its engine");
  expect(await screen(page)).toContain("kept");

  await rm(join(goober.dir, "home/no"));
  await expect(note(page)).toContainText("Goober's engine stopped");
  // What was on the screen can still be read, and a new one can be opened.
  expect(await screen(page)).toContain("kept");
  await expect(tabs(page)).toHaveText(["Shell 1ended"]);
  await openShell(page);
  await tabs(page).first().click();
  await note(page).getByRole("button", { name: "Close" }).click();
  await expect(tabs(page)).toHaveText(["Shell 2"]);
});

test("after a connection that broke off the same shell goes on", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await page.keyboard.type("echo befo''re\n");
  await shows(page, /^before$/m);
  const engine = await goober.enginePid();
  const broken = await goober.app.evaluate(() => {
    const { Socket } = process.getBuiltinModule("node:net");
    const { _getActiveHandles } = process as unknown as {
      _getActiveHandles: () => unknown[];
    };
    const own: unknown[] = [process.stdin, process.stdout, process.stderr];
    const sockets = _getActiveHandles
      .call(process)
      .filter((each) => each instanceof Socket && !own.includes(each));
    for (const each of sockets) (each as { destroy(): void }).destroy();
    return sockets.length;
  });
  expect(broken).toBeGreaterThanOrEqual(2);
  await expect
    .poll(() => page.evaluate(() => window.statuses.map(({ state }) => state)))
    .toContain("reconnecting");
  await goober.connected();
  expect(await goober.enginePid()).toBe(engine);
  await expect(note(page)).toBeHidden();
  await page.keyboard.type("echo aft''er\n");
  await shows(page, /^before$.*^after$/ms);
});

test("a terminal that another window uses says so, and can be tried again", async ({
  goober,
}) => {
  const page = await start(goober);
  // Each time that the app looks at a terminal it gets a port.
  await page.evaluate(() => {
    const ports = { count: 0 };
    Object.assign(window, { ports });
    window.addEventListener(
      "message",
      (event) => {
        ports.count += event.ports.length;
      },
      true,
    );
  });
  const looks = () =>
    page.evaluate(
      () => (window as unknown as { ports: { count: number } }).ports.count,
    );
  // Somebody else has started it, and is still there.
  const other = await EngineClient.connect(goober.dir);
  const params = { argv: ["/bin/cat"], cols: 80, rows: 24 };
  await other.call("terminal.spawn", params);
  await tabs(page).click();
  await expect(note(page)).toContainText("in use by another window");
  // After a reconnect that can be the app itself, so it has tried twice.
  expect(await looks()).toBe(2);
  await note(page).getByRole("button", { name: "Try again" }).click();
  await expect.poll(looks).toBe(4);
  await expect(note(page)).toContainText("in use by another window");
  other.close();
  await note(page).getByRole("button", { name: "Try again" }).click();
  await expect(note(page)).toBeHidden();
  await tabs(page).click();
  await page.keyboard.type("mine\n");
  await shows(page, /^mine\nmine$/m);
});

test("a paste with line breaks is shown before it goes in", async ({
  goober,
}) => {
  const page = await start(goober);
  await run(page, RECORDER);
  await shows(page, /up/);
  await paste(page, "one word");
  await expect.poll(() => got(goober)).toBe("one word");

  await paste(page, 'rm -r important\necho "\u{202e}gone"\x1b[201~\n');
  await expect(dialog(page)).toContainText("Paste 2 lines?");
  await expect(dialog(page)).toContainText("One control character");
  await expect(dialog(page).locator("pre")).toHaveText(
    'rm -r important\necho "<U+202E>gone"[201~\n',
    { useInnerText: true },
  );
  // Return, pressed out of habit, pastes nothing.
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  expect(await got(goober)).toBe("one word");

  await paste(page, "a\nb");
  await dialog(page).getByRole("button", { name: "Paste" }).click();
  await expect.poll(() => got(goober)).toBe("one worda\rb");
  await expect(field(page)).toBeFocused();
  expect(await violations(page)).toEqual([]);
});

test("keys of the app stay in the app, and all others are the program's", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await run(page, RECORDER);
  await shows(page, /up/);
  // None of these types anything.
  for (const key of [
    "Meta+Enter",
    "Meta+Backspace",
    "Meta+ArrowLeft",
    "Meta+k",
    "Meta+Escape",
    "Meta+Shift+x",
  ])
    await page.keyboard.press(key);
  // And these are keys of programs, so the app leaves them alone.
  for (const key of ["Tab", "Control+t", "Control+c", "Escape", "F6", "q"])
    await page.keyboard.press(key);
  const keys = "\t\x14\x03\x1b\x1b[17~q";
  await expect.poll(() => got(goober)).toBe(keys);

  await page.keyboard.press("Meta+Shift+BracketLeft");
  await expect(tabs(page).first()).toHaveAttribute("aria-selected", "true");
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Meta+Shift+BracketRight");
  await expect(tabs(page).last()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Meta+t");
  await expect(tabs(page)).toHaveCount(3);
  await shows(page, /ready>/);
  expect(await got(goober)).toBe(keys);

  // Out of the terminal, along the tabs and back in, without a mouse.
  await page.keyboard.press("Meta+ArrowUp");
  await expect(tabs(page).last()).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(tabs(page).nth(1)).toBeFocused();
  await expect(tabs(page).nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await expect(field(page)).toBeFocused();
  await page.keyboard.type("!");
  await expect.poll(() => got(goober)).toBe(`${keys}!`);
  await page.keyboard.press("Meta+ArrowUp");
  await page.keyboard.press("Delete");
  await expect(dialog(page)).toContainText("End Shell 2?");
  await page.keyboard.press("Escape");
  await expect(tabs(page).nth(1)).toBeFocused();
});

/** Click a cell of the terminal. Rows and columns count from 0. */
async function clickCell(
  page: Page,
  row: number,
  column: number,
  meta = false,
) {
  const box = await pane(page).locator(".xterm-screen").boundingBox();
  // The field that is typed into is as large as the cell that it is over.
  const cell = await field(page).evaluate((field) => [
    Number.parseFloat(field.style.width),
    Number.parseFloat(field.style.height),
  ]);
  const [width = 0, height = 0] = cell;
  if (!box || !width || !height) throw new Error("there is no screen");
  const x = box.x + (column + 0.5) * width;
  const y = box.y + (row + 0.5) * height;
  await page.mouse.move(x, y);
  await page.mouse.move(x + 1, y);
  if (meta) await page.keyboard.down("Meta");
  await page.mouse.click(x, y);
  if (meta) await page.keyboard.up("Meta");
}

test("a link shows where it leads, and opens only from there", async ({
  goober,
}) => {
  const page = await start(goober);
  await goober.app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  const opened = () =>
    goober.app.evaluate(
      () => (globalThis as unknown as { opened: string[] }).opened,
    );
  const link = (address: string, text: string) =>
    `\\033]8;;${address}\\007${text}\\033]8;;\\007\\r\\n`;
  const lines = [
    "https://example.com/plain\\r\\n",
    link("https://evil.example/?x=1", "https://good.example/"),
    link("javascript:alert(1)", "a script that is no link"),
    link("http://localhost:3000/a?b=1", "a server of my own"),
    link("http://localhost.evil.example/", "not a server of my own"),
  ].join("");
  const recorder = `stty raw -echo; printf '${lines}'; exec cat > "$HOME/got"`;
  await run(page, recorder);
  await shows(page, /not a server of my own/);

  await clickCell(page, 0, 10);
  await expect(dialog(page)).toContainText("Open example.com?");
  await expect(dialog(page).locator("textarea")).toHaveValue(
    "https://example.com/plain",
  );
  expect(await opened()).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toHaveCount(0);
  expect(await opened()).toEqual([]);

  // The text says one address and it leads to another.
  await clickCell(page, 1, 10);
  await expect(dialog(page)).toContainText("Open evil.example?");
  await dialog(page).getByRole("link").click();
  await expect.poll(opened).toEqual(["https://evil.example/?x=1"]);
  await expect(dialog(page)).toHaveCount(0);

  await clickCell(page, 2, 5);
  await expect(dialog(page)).toHaveCount(0);
  // Something on this Mac opens too, after a question each time.
  for (const count of [2, 3]) {
    // The emulator looks for links in each cell that the pointer comes to.
    await clickCell(page, 5, 1);
    await clickCell(page, 3, 5);
    await expect(dialog(page)).toContainText("Open localhost:3000?");
    await expect(dialog(page).locator("textarea")).toHaveValue(
      "http://localhost:3000/a?b=1",
    );
    await expect(dialog(page)).toContainText("runs on this Mac");
    await expect(dialog(page).getByRole("checkbox")).toHaveCount(0);
    await dialog(page).getByRole("link").click();
    await expect.poll(async () => (await opened()).length).toBe(count);
    await expect(dialog(page)).toHaveCount(0);
  }
  expect((await opened()).at(-1)).toBe("http://localhost:3000/a?b=1");
  // What only looks like it does not.
  await clickCell(page, 4, 5);
  await expect(dialog(page)).toContainText("Open localhost.evil.example?");
  await expect(dialog(page)).toContainText("opens only https");
  await expect(dialog(page).getByRole("link")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);

  // Without a mouse, all of them at once.
  await pane(page).getByRole("button", { name: /Links/ }).focus();
  await page.keyboard.press("Enter");
  await expect(dialog(page).locator("textarea")).toHaveCount(5);
  await expect(dialog(page).getByRole("link")).toHaveCount(4);
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  expect(await opened()).toHaveLength(3);
  expect(await got(goober)).toBe("");
});

test("a program that follows the mouse gets clicks, but not those on a link with Command", async ({
  goober,
}) => {
  const page = await start(goober);
  await run(
    page,
    `stty raw -echo; printf '\\033[?1000h\\033[?1006hhttps://example.com/'; exec cat > "$HOME/got"`,
  );
  await shows(page, /example/);
  await clickCell(page, 0, 10, true);
  await expect(dialog(page)).toContainText("Open example.com?");
  await page.keyboard.press("Escape");
  expect(await got(goober)).toBe("");
  await clickCell(page, 0, 10);
  await expect.poll(() => got(goober)).toMatch(/\[<0;\d+;1M.*\[<0;\d+;1m/);
  await expect(dialog(page)).toHaveCount(0);
});

test("a bell and a title, from a program nobody looks at", async ({
  goober,
}) => {
  const page = await start(goober);
  const gate = join(goober.dir, "home/go");
  await run(
    page,
    `printf first; read go; printf '\\033]0;tests \\342\\200\\256 running\\007waiting'; while [ ! -e "$HOME/go" ]; do sleep 0.1; done; printf '\\007\\007\\007'; exec cat`,
  );
  await shows(page, /first/);
  await page.keyboard.press("Enter");
  await shows(page, /waiting/);
  await expect(tabs(page)).toHaveText(["Shell 1tests running"]);
  await openShell(page);
  await writeFile(gate, "");
  await expect(tabs(page).first()).toHaveText(/wants your attention$/);
  await expect(tabs(page).last()).not.toHaveText(/attention/);
  await tabs(page).first().click();
  await expect(tabs(page).first()).not.toHaveText(/attention/);
});

test("the terminals of a project are its own, and start in its folder", async ({
  goober,
}) => {
  const folder = await tempDir();
  const page = await start(goober);
  try {
    type Made = Versioned<{ id: string }>;
    const channel = await call<Made>(page, "channel.create", {
      name: "Growth",
      agents: [],
    });
    await call(page, "project.create", {
      channel_id: channel.value.id,
      name: "checkout",
      workspace: { kind: "folder", path: folder },
    });
    await openShell(page);
    const where = page.getByRole("combobox", { name: "Terminals in" });
    await where.selectOption({ label: "\u{2068}checkout\u{2069}" });
    await expect(tabs(page)).toHaveCount(0);
    await openShell(page);
    await page.keyboard.type("basename $PWD\n");
    await shows(page, new RegExp(`^${basename(folder)}$`, "m"));
    await expect(tabs(page)).toHaveText(["Shell 2"]);
    await where.selectOption({ label: "your home folder" });
    await expect(tabs(page)).toHaveText(["Shell 1"]);
  } finally {
    await goober.stopEngine();
    await rm(folder, { recursive: true, force: true });
  }
});

test("a terminal can be used with a screen reader, large text and little room", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await page.keyboard.type("echo read''able\n");
  await shows(page, /^readable$/m);
  await expect(field(page)).toHaveAccessibleName("Shell 1");
  await expect(field(page)).toHaveAccessibleDescription(
    /Command and Up Arrow leaves/,
  );
  expect(await violations(page)).toEqual([]);

  const columns = async () => {
    await page.keyboard.type("clear; echo wide=$COLUMNS.\n");
    await shows(page, /^wide=\d+\.$/m);
    return Number(/^wide=(\d+)\.$/m.exec(await screen(page))?.[1]);
  };
  const fits = () =>
    page.evaluate(() => {
      const { scrollWidth, clientWidth } = document.documentElement;
      const well = document
        .querySelector(".terminal-pane:not([hidden] *) .terminal-well")
        ?.getBoundingClientRect();
      const screen = document
        .querySelector(".terminal-pane:not([hidden] *) .xterm-screen")
        ?.getBoundingClientRect();
      return (
        scrollWidth <= clientWidth &&
        well !== undefined &&
        screen !== undefined &&
        screen.width <= well.width &&
        screen.height <= well.height &&
        well.height > 100
      );
    });
  const usual = await columns();
  expect(usual).toBeGreaterThan(80);
  await page.evaluate(() => {
    const { style } = document.documentElement;
    style.setProperty("--text-scale", "2");
    style.setProperty("--code-size", "26");
  });
  await expect.poll(columns).toBeLessThan(0.6 * usual);
  await expect.poll(fits).toBe(true);
  expect(await violations(page)).toEqual([]);

  await goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.setContentSize(480, 600),
  );
  await expect.poll(fits).toBe(true);
  expect(await violations(page)).toEqual([]);
  // Everything but the terminal itself, which keeps Tab.
  await page.locator(".tab-open").focus();
  await page.keyboard.press("Meta+ArrowUp");
  await expect(tabs(page)).toBeFocused();
});

test("sizes_spacing: a terminal follows the font for code, its size and the palette, and keeps what is in it", async ({
  goober,
}) => {
  const page = await start(goober);
  await openShell(page);
  await page.keyboard.type("kept=still; seq -f 'line %g' 1 200\n");
  await shows(page, /^line 200$/m);
  /** How the terminal is drawn. Its canvases are as large as its rows. */
  const look = () =>
    page.evaluate(() => {
      const pane = document.querySelector(".terminal-pane:not([hidden] *)");
      const rows = pane?.querySelectorAll(".xterm-accessibility-tree > div");
      const box = pane?.querySelector(".xterm-screen")?.getBoundingClientRect();
      const behind = pane?.querySelector(".xterm-scrollable-element");
      return {
        row: (box?.height ?? 0) / (rows?.length ?? 1),
        ground: getComputedStyle(behind as Element).backgroundColor,
      };
    });
  const row = async () => (await look()).row;
  const set = (key: string, value: string | number) =>
    call(page, "settings.set", { key, value });
  const { row: usual, ground } = await look();
  expect(usual).toBeGreaterThan(10);

  await set("look.mono_size", 20);
  await expect.poll(row).toBeGreaterThan(1.4 * usual);
  const large = await row();
  // The lines of Menlo are closer to each other.
  await set("look.mono", "menlo");
  await expect.poll(row).toBeLessThan(large);
  // The text around it has a size of its own.
  const menlo = await row();
  await set("look.size", 18);
  await expect
    .poll(() => page.evaluate(() => getComputedStyle(document.body).fontSize))
    .toBe("18px");
  expect(await row()).toBe(menlo);
  await set("look.palette", "paper");
  await expect.poll(async () => (await look()).ground).not.toBe(ground);

  // The same shell, and all that it has printed, up to what has scrolled away.
  await shows(page, /^line 200$/m);
  await expect
    .poll(async () => {
      await page.keyboard.press("Shift+PageUp");
      return screen(page);
    })
    .toMatch(/^line 1$/m);
  await page.keyboard.type("clear; echo $kept there\n");
  await shows(page, /^still there$/m);
  await expect(tabs(page)).toHaveCount(1);

  // The keys for the standard look are the app's here too.
  await page.keyboard.press("Alt+Meta+Digit0");
  await expect.poll(row).toBe(usual);
  await expect.poll(async () => (await look()).ground).toBe(ground);
  await page.keyboard.type("echo only th''is\n");
  await shows(page, /^only this$/m);
});

test("without a terminal everything can be reached with Tab", async ({
  goober,
}) => {
  const page = await start(goober);
  await expect(page.getByText("No terminal is open here")).toBeVisible();
  await expectReachable(page);
  expect(await violations(page)).toEqual([]);
});
