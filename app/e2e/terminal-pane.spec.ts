// The terminal pane against the real engine, on a page where its inside can be
// looked at. How the app shows it is in terminal.spec.ts.

import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Terminal, Versioned } from "@goober/protocol";
import type { Page } from "@playwright/test";
import type {} from "../bench/prod/stage.ts";
import { CREDIT } from "../src/renderer/terminal/emulator/feed.ts";
import { MOST_PIXELS } from "../src/renderer/terminal/emulator/graphics.ts";
import { expect, type Goober, STAGE, test } from "./goober.ts";

const ESC = "\x1b";

/** Nobody's own start-up files are run. They are empty in this home. */
async function start(goober: Goober, switches?: string[]): Promise<Page> {
  for (const name of [".zshenv", ".zprofile", ".zshrc", ".zlogin"])
    await writeFile(join(goober.dir, "home", name), "");
  return launch(goober, switches);
}

async function launch(goober: Goober, switches: string[] = []): Promise<Page> {
  const page = await goober.launch({
    app: STAGE,
    env: { SHELL: "/bin/zsh" },
    switches,
  });
  await connected(page);
  return page;
}

const connected = (page: Page) =>
  expect
    .poll(() => page.evaluate(() => window.statuses.at(-1)?.state))
    .toBe("connected");

/** A program of its own. Its size is the one the pane will have. */
async function spawn(
  page: Page,
  argv: string[],
  size = { cols: 80, rows: 24 },
): Promise<string> {
  const made = (await page.evaluate(
    (params) => window.stage.call("terminal.spawn", params),
    { argv, ...size },
  )) as Versioned<Terminal>;
  return made.value.id;
}

/** Runs a line of sh, with `$1` and so on. */
const sh = (line: string, ...args: string[]) => [
  "/bin/sh",
  "-c",
  line,
  "sh",
  ...args,
];

/**
 * Show a dot, wait for a key, print exactly this on an empty screen, and then
 * write what comes into the file `got` in the home folder. The wait is so that
 * the pane sees it live.
 */
const printing = (text: string) =>
  sh(
    [
      "stty raw -echo",
      "printf .",
      "dd bs=1 count=1 >/dev/null 2>&1",
      `printf '\\033[H\\033[2J%s' "$1"`,
      'exec cat > "$HOME/got"',
    ].join("; "),
    text,
  );

const mount = (page: Page, id: string, options = {}) =>
  page.evaluate(([id, options]) => window.stage.mount(id, options), [
    id,
    options,
  ] as const);

const text = (page: Page, pane: number) =>
  page.evaluate((pane) => window.stage.text(pane), pane);

const seen = (page: Page, pane: number) =>
  page.evaluate((pane) => window.stage.seen(pane), pane);

const state = (page: Page, pane: number) =>
  page.evaluate((pane) => window.stage.state(pane).is, pane);

const live = (page: Page, pane: number) =>
  expect.poll(() => state(page, pane)).toBe("live");

const quiet = (page: Page, pane: number) =>
  page.evaluate((pane) => window.stage.quiet(pane), pane);

const type = (page: Page, pane: number, data: string) =>
  page.evaluate(([pane, data]) => window.stage.type(pane, data), [
    pane,
    data,
  ] as const);

const errors = (page: Page) => page.evaluate(() => window.stage.errors);

const got = (goober: Goober) =>
  readFile(join(goober.dir, "home/got"), "utf8").catch(() => "");

/** A pane whose program has printed `text` while the pane was looking. */
async function show(page: Page, text: string): Promise<number> {
  const pane = await mount(page, await spawn(page, printing(text)));
  await go(page, pane);
  return pane;
}

async function go(page: Page, pane: number): Promise<void> {
  await expect.poll(() => text(page, pane)).toBe(".");
  const feed = () => page.evaluate((pane) => window.stage.feed(pane), pane);
  const { received } = await feed();
  await type(page, pane, "x");
  await expect
    .poll(async () => (await feed()).received)
    .toBeGreaterThan(received);
  await quiet(page, pane);
}

test("twelve panes have eight contexts, and hidden ones have none", async ({
  goober,
}) => {
  const page = await start(goober);
  for (let i = 0; i < 12; i++) {
    const pane = await show(page, `pane ${i}`);
    expect(await text(page, pane)).toBe(`pane ${i}`);
  }
  const contexts = () =>
    page.evaluate(() => {
      const { contexts } = window.stage;
      return { live: contexts.live(), max: contexts.max };
    });
  expect(await contexts()).toEqual({ live: 8, max: 8 });
  // The text is there either way, and all of it is drawn.
  for (let i = 0; i < 12; i++) expect(await text(page, i)).toBe(`pane ${i}`);
  await page.evaluate(() => {
    for (let i = 0; i < 12; i++) window.stage.show(i, false);
  });
  expect(await contexts()).toEqual({ live: 0, max: 8 });
  await page.evaluate(() => window.stage.show(3, true));
  expect(await contexts()).toEqual({ live: 1, max: 8 });
  expect(await text(page, 3)).toBe("pane 3");
  expect(await errors(page)).toEqual([]);
});

test("a lost context loses no text, and drawing goes on", async ({
  goober,
}) => {
  const page = await start(goober);
  const pane = await show(page, "still here");
  const drawing = () =>
    page.evaluate((pane) => window.stage.picture(pane), pane);
  expect(await drawing()).toEqual({ visible: 9, missing: 0 });
  await page.evaluate((pane) => window.stage.loseContext(pane), pane);
  const live = () => page.evaluate(() => window.stage.contexts.live());
  await expect.poll(live).toBe(0);
  expect(await text(page, pane)).toBe("still here");
  // Drawn with elements of the page meanwhile.
  await expect(page.locator(".xterm-rows")).toContainText("still here");
  await expect.poll(live).toBe(1);
  expect(await text(page, pane)).toBe("still here");
  expect(await drawing()).toEqual({ visible: 9, missing: 0 });
  expect(await errors(page)).toEqual([]);
});

/** What a full-screen program and one with many styles leave behind. */
const FIXTURES: Record<string, string> = {
  styles: [
    ...[1, 2, 3, 4, 7, 9].map((n) => `${ESC}[${n}mstyle ${n}${ESC}[0m `),
    "\r\n",
    ...Array.from({ length: 8 }, (_, i) => `${ESC}[3${i};4${7 - i}m ${i} `),
    ...Array.from({ length: 8 }, (_, i) => `${ESC}[9${i};10${7 - i}m ${i} `),
    `${ESC}[0m\r\n${ESC}[38;5;196;48;5;59m palette ${ESC}[0m`,
    `${ESC}[38;2;1;200;3;48;2;90;128;7m exact ${ESC}[0m\r\n`,
    `wide: 漢字 한국어 ✅ 😀 🪄 🫠 | ⏺ ✓ e\u{301}\r\n`,
    `${ESC}[44mto the end${ESC}[K${ESC}[0m\r\n`,
    `${ESC}]8;;https://example.com/\x07a link${ESC}]8;;\x07\r\n`,
    "wrapped ".repeat(30),
  ].join(""),
  "full screen": [
    `${ESC}[?1049h${ESC}[2J${ESC}[1;1H${ESC}[7mfile.txt${ESC}[K${ESC}[0m`,
    ...Array.from({ length: 12 }, (_, i) => `${ESC}[${i + 3};4Hline ${i}`),
    `${ESC}[5;10r${ESC}[10;1H\r\nscrolled\r\n${ESC}[r${ESC}[7;9H`,
  ].join(""),
};

test("reattach: after a reload the same screen is back, cell by cell", async ({
  goober,
}) => {
  let page = await start(goober);
  const ids: string[] = [];
  const before: unknown[] = [];
  const look = (pane: number) =>
    page.evaluate(
      (pane) => [window.stage.size(pane), window.stage.cells(pane)],
      pane,
    );
  for (const text of Object.values(FIXTURES)) {
    const id = await spawn(page, printing(text));
    const pane = await mount(page, id);
    await go(page, pane);
    ids.push(id);
    // What came live is what the engine has.
    expect(
      await page.evaluate((pane) => window.stage.compare(pane), pane),
    ).toBe(0);
    before.push(await look(pane));
  }
  expect(JSON.stringify(before)).toContain("漢");

  await page.reload();
  await page.evaluate(() => {
    window.statuses = [];
    window.goober.onStatus((status) => window.statuses.push(status));
  });
  await connected(page);
  for (const [i, id] of ids.entries()) {
    const pane = await mount(page, id);
    await live(page, pane);
    expect(await look(pane)).toEqual(before[i]);
  }

  // And in another app, which has nothing left of this one.
  await goober.close();
  page = await launch(goober);
  for (const [i, id] of ids.entries()) {
    const pane = await mount(page, id);
    await live(page, pane);
    expect(await look(pane)).toEqual(before[i]);
  }
  expect(await errors(page)).toEqual([]);
});

test("a character takes as many cells here as in the engine", async ({
  goober,
}) => {
  const page = await start(goober);
  // After each of them the program asks where the cursor is.
  const all = ["é", "e\u{301}", "漢", "✅", "😀", "🪄", "🫠", "⏺", "✓", "─"];
  await show(page, all.map((each) => `\r\n${each}${ESC}[6n`).join(""));
  const said = /\[(\d+);(\d+)R/g;
  await expect
    .poll(async () => [...(await got(goober)).matchAll(said)].length)
    .toBe(all.length);
  const engine = [...(await got(goober)).matchAll(said)].map(([, , column]) =>
    Number(column),
  );
  expect(engine).toEqual([2, 2, 3, 3, 3, 3, 3, 2, 2, 2]);
  // Here the characters are followed by a mark, which is in the same column.
  const marked = await show(page, all.map((each) => `\r\n${each}|`).join(""));
  const cells = await page.evaluate((pane) => window.stage.cells(pane), marked);
  const columns = all.map(
    (_, row) => (cells[row + 1] ?? []).findIndex(([text]) => text === "|") + 1,
  );
  expect(columns).toEqual(engine);
  expect(await errors(page)).toEqual([]);
});

const QUESTIONS = [
  `${ESC}[c${ESC}[>c${ESC}[5n${ESC}[6n${ESC}[?6n`,
  `${ESC}[4$p${ESC}[?2026$p${ESC}P$qm${ESC}\\`,
  `${ESC}[14t${ESC}[16t${ESC}[18t${ESC}[21t`,
  `${ESC}]4;1;?\x07${ESC}]10;?\x07${ESC}]11;?\x07${ESC}]12;?\x07`,
].join("");

test("query_replies: the pane answers no question of a program", async ({
  goober,
}) => {
  const page = await start(goober);
  const steady = async () => {
    let last = "";
    await expect
      .poll(async () => {
        const before = last;
        last = await got(goober);
        return last !== "" && last === before;
      })
      .toBe(true);
    return last;
  };
  const pane = await show(page, `${QUESTIONS}done`);
  expect(await text(page, pane)).toBe("done");
  expect((await seen(page, pane)).sent).toEqual([]);
  const withPane = await steady();
  expect(withPane).toContain(`${ESC}[0n`);

  // The same program without a pane gets the same, which is the engine's.
  await writeFile(join(goober.dir, "home/got"), "");
  const size = await page.evaluate((pane) => window.stage.size(pane), pane);
  const id = await spawn(page, printing(`${QUESTIONS}done`), size);
  await page.evaluate(
    (id) => window.stage.call("terminal.input", { id, data: "x" }),
    id,
  );
  expect(await steady()).toBe(withPane);
});

test("osc52: a program neither writes nor reads the clipboard", async ({
  goober,
}) => {
  const page = await start(goober);
  // Nothing here touches the real one: whoever asks for it is counted.
  await goober.app.evaluate(({ clipboard }) => {
    const asked: string[] = [];
    Object.assign(globalThis, { asked });
    for (const name of ["writeText", "write", "readText", "read"] as const)
      clipboard[name] = (() => asked.push(name)) as never;
  });
  await page.evaluate(() => {
    const asked: string[] = [];
    Object.assign(window, { asked });
    for (const name of ["writeText", "write", "readText", "read"])
      Object.defineProperty(navigator.clipboard, name, {
        value: async () => asked.push(name),
      });
    for (const kind of ["copy", "cut", "paste"])
      document.addEventListener(kind, () => asked.push(kind), true);
    document.execCommand = (name) => asked.push(name) > 0;
  });
  const write = `${ESC}]52;c;${btoa("from a program")}\x07`;
  const pane = await show(
    page,
    `${write}${ESC}]52;p;${btoa("and again")}${ESC}\\${ESC}]52;c;?\x07done`,
  );
  expect(await text(page, pane)).toBe("done");
  const asked = () => (globalThis as unknown as { asked: string[] }).asked;
  expect(await page.evaluate(asked)).toEqual([]);
  expect(await goober.app.evaluate(asked)).toEqual([]);
  expect((await seen(page, pane)).sent).toEqual([]);
  expect(await got(goober)).toBe("");
});

/** As if the user had pasted `text`. The clipboard has no part in it. */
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

test("paste_escape: a paste cannot end itself and go on as typed", async ({
  goober,
}) => {
  const page = await start(goober);
  // A program that wants to know what is pasted.
  const pane = await show(page, `${ESC}[?2004hready`);
  await page.evaluate((pane) => window.stage.focus(pane), pane);
  await paste(page, `safe${ESC}[201~\ntouch "$HOME/pwned"\n`);
  // The user sees it first, and nothing has gone in.
  const { pastes, sent } = await seen(page, pane);
  expect(pastes).toMatchObject([{ lines: 2, removed: 1, ask: true }]);
  expect(sent).toEqual([]);
  expect(await got(goober)).toBe("");

  await page.evaluate((pane) => {
    const [paste] = window.stage.seen(pane).pastes;
    if (paste) window.stage.insert(pane, paste);
  }, pane);
  const inside = 'safe[201~\rtouch "$HOME/pwned"\r';
  await expect.poll(() => got(goober)).toBe(`${ESC}[200~${inside}${ESC}[201~`);

  // One line goes in without a question.
  await writeFile(join(goober.dir, "home/got"), "");
  await paste(page, "one line");
  expect((await seen(page, pane)).pastes).toHaveLength(1);
  await expect.poll(() => got(goober)).toContain("one line");
});

test("a megabyte can be pasted, and nothing of it is missing", async ({
  goober,
}) => {
  const page = await start(goober);
  const pane = await show(page, "ready");
  await page.evaluate((pane) => window.stage.focus(pane), pane);
  const line = "a line of some text, 漢字 and 😀\n";
  const text = line.repeat(Math.ceil(1_000_000 / Buffer.byteLength(line)));
  await paste(page, text);
  await page.evaluate((pane) => {
    const [paste] = window.stage.seen(pane).pastes;
    if (paste) window.stage.insert(pane, paste);
  }, pane);
  const wanted = text.replaceAll("\n", "\r");
  await expect
    .poll(async () => (await got(goober)).length, { timeout: 120_000 })
    .toBe(wanted.length);
  expect((await got(goober)) === wanted).toBe(true);
  expect((await seen(page, pane)).untyped).toEqual([]);
});

test("a program that prints without end waits for the pane", async ({
  goober,
}) => {
  const page = await start(goober);
  const pane = await mount(
    page,
    await spawn(page, sh("read go; yes 'a line without end'")),
  );
  await live(page, pane);
  await type(page, pane, "\r");
  const feed = () => page.evaluate((pane) => window.stage.feed(pane), pane);
  await expect
    .poll(async () => (await feed()).received)
    .toBeGreaterThan(20 * CREDIT);
  const { mostWaiting } = await feed();
  expect(mostWaiting).toBeGreaterThan(0);
  expect(mostWaiting).toBeLessThanOrEqual(CREDIT);
  // It can still be stopped from the keyboard, while it goes on.
  await page.evaluate((pane) => window.stage.focus(pane), pane);
  await page.keyboard.press("Control+c");
  await expect.poll(() => state(page, pane)).toBe("finished");
  expect(await errors(page)).toEqual([]);
});

test("new colours that come slowly and never end do not pile up", async ({
  goober,
}) => {
  // A letter has four times as many pixels on a fine display as on another one,
  // where a minute of them doesn't reach the limit.
  const page = await start(goober, ["--force-device-scale-factor=2"]);
  expect(await page.evaluate(() => devicePixelRatio)).toBe(2);
  const pane = await show(page, "");
  const { most_pixels, activations, renewals, pixels } = await page.evaluate(
    async (pane) => ({
      ...(await window.stage.drip(pane, 0, 900)),
      renewals: window.stage.graphics.renewals,
      pixels: window.stage.graphics.pixels,
    }),
    pane,
  );
  // The colour guard has nothing to say about them.
  expect(activations).toBe(0);
  expect(renewals).toBeGreaterThan(0);
  expect(pixels).toBeGreaterThan(0);
  // What is drawn until a pane can start over comes on top.
  expect(most_pixels).toBeLessThan(1.5 * MOST_PIXELS);
  // Every word is there, also those that were drawn right after it.
  const picture = await page.evaluate(
    (pane) => window.stage.picture(pane),
    pane,
  );
  expect(picture.visible).toBeGreaterThan(500);
  expect(picture.missing).toBe(0);
  expect(await page.evaluate(() => window.stage.contexts.max)).toBe(1);
  expect(await errors(page)).toEqual([]);
});

/** Words in many colours, as many lines as a full screen and then some. */
function colourful(colors: number, lines: number, seed: number): string {
  let state = seed;
  const random = (below: number) => {
    state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
    return (state >> 8) % below;
  };
  const step = Math.cbrt(colors);
  const part = () =>
    Math.round(96 + (159 * random(Math.round(step))) / (step - 1));
  let text = "";
  for (let line = 0; line < lines; line++) {
    for (let word = 0; word < 16; word++) {
      text += `${ESC}[38;2;${part()};${part()};${part()}m`;
      for (let i = 0; i < 5; i++)
        text += String.fromCharCode(0x21 + random(0x5d));
    }
    text += `${ESC}[0m\r\n`;
  }
  return text;
}

test("no character stays away wherever the output stops", async ({
  goober,
}) => {
  const page = await start(goober);
  const pane = await mount(page, await spawn(page, ["/bin/cat"]), {
    fontSize: 13,
  });
  await live(page, pane);
  // Each fills the screen. After a few of them the pictures of the characters
  // are moved together, in the middle of drawing.
  const texts = Array.from({ length: 40 }, (_, i) => colourful(512, 40, i + 1));
  const stopped = await page.evaluate(
    ([pane, texts]) => window.stage.printEach(pane, texts),
    [pane, texts] as const,
  );
  expect(stopped).toBeUndefined();
  expect(await errors(page)).toEqual([]);
});

for (const [name, colors, lines] of [
  ["512 colours", 512, 6_000],
  ["any colour there is", 160 ** 3, 12_000],
] as const)
  test(`no_dropped_characters: ${name}, at a size one can read`, async ({
    goober,
  }) => {
    const page = await start(goober);
    const panes: number[] = [];
    const sizes: number[] = [];
    for (let i = 0; i < 3; i++) {
      const file = join(goober.dir, `home/text-${i}`);
      const text = colourful(colors, lines, i + 1);
      await writeFile(file, text);
      // The terminal puts a return before each end of a line.
      sizes.push(text.length + lines);
      const program = sh('read go; cat "$1"; exec cat > /dev/null', file);
      const pane = await mount(page, await spawn(page, program), {
        fontSize: 13,
      });
      await live(page, pane);
      panes.push(pane);
    }
    for (const pane of panes) await type(page, pane, "\r");
    for (const [i, pane] of panes.entries()) {
      const feed = () => page.evaluate((pane) => window.stage.feed(pane), pane);
      // All of it. A slow machine can pause in the middle for any time.
      await expect
        .poll(async () => (await feed()).received, { timeout: 120_000 })
        .toBeGreaterThanOrEqual(sizes[i] as number);
      await quiet(page, pane);
      const picture = await page.evaluate(
        (pane) => window.stage.picture(pane),
        pane,
      );
      expect(picture.visible).toBeGreaterThan(500);
      expect(picture.missing).toBe(0);
      // The colours may be rounded. The text may not be another one.
      expect(
        await page.evaluate((pane) => window.stage.compare(pane, false), pane),
      ).toBe(0);
      const { activations } = await feed();
      if (colors === 512) expect(activations).toBe(0);
      else expect(activations).toBeGreaterThan(0);
    }
    expect(await errors(page)).toEqual([]);
  });
