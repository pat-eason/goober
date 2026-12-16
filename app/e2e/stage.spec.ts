// The terminal pane against the real engine, on a page where its inside can be
// looked at. How the app shows it is in terminal.spec.ts.

import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Terminal, Versioned } from "@goober/protocol";
import type { Page } from "@playwright/test";
import type {} from "../bench/prod/stage.ts";
import { expect, type Goober, STAGE, test } from "./goober.ts";

const ESC = "\x1b";

/** Nobody's own start-up files are run. They are empty in this home. */
async function start(goober: Goober, engine?: string): Promise<Page> {
  for (const name of [".zshenv", ".zprofile", ".zshrc", ".zlogin"])
    await writeFile(join(goober.dir, "home", name), "");
  await mkdir(join(goober.dir, "home/bin"), { recursive: true });
  const page = await goober.launch({
    app: STAGE,
    env: { SHELL: "/bin/zsh" },
    ...(engine ? { engine } : {}),
  });
  await expect
    .poll(() => page.evaluate(() => window.statuses.at(-1)?.state))
    .toBe("connected");
  return page;
}

/** A program of its own, or a shell. */
async function spawn(page: Page, ...argv: string[]): Promise<string> {
  const made = (await page.evaluate(
    (argv) => window.stage.call("terminal.spawn", { argv, cols: 80, rows: 24 }),
    argv,
  )) as Versioned<Terminal>;
  return made.value.id;
}

/** Print exactly this, and then wait for input without showing it. */
const printing = (text: string) => [
  "/bin/sh",
  "-c",
  'stty raw -echo; printf %s "$1"; cat >/dev/null',
  "print",
  text,
];

const mount = (page: Page, id: string, options = {}) =>
  page.evaluate(([id, options]) => window.stage.mount(id, options), [
    id,
    options,
  ] as const);

const text = (page: Page, pane: number) =>
  page.evaluate((pane) => window.stage.text(pane), pane);

const live = (page: Page, pane: number) =>
  expect
    .poll(() => page.evaluate((pane) => window.stage.state(pane).is, pane))
    .toBe("live");

const errors = (page: Page) => page.evaluate(() => window.stage.errors);

test("twelve panes have eight contexts, and hidden ones have none", async ({
  goober,
}) => {
  const page = await start(goober);
  for (let i = 0; i < 12; i++) {
    const pane = await mount(page, await spawn(page, ...printing(`pane ${i}`)));
    await expect.poll(() => text(page, pane)).toBe(`pane ${i}`);
  }
  const contexts = () =>
    page.evaluate(() => {
      const { contexts } = window.stage;
      return { live: contexts.live(), max: contexts.max, lost: contexts.lost };
    });
  expect(await contexts()).toEqual({ live: 8, max: 8, lost: 0 });
  // The text is there either way.
  for (let i = 0; i < 12; i++) expect(await text(page, i)).toBe(`pane ${i}`);
  await page.evaluate(() => {
    for (let i = 0; i < 12; i++) window.stage.show(i, false);
  });
  expect(await contexts()).toMatchObject({ live: 0, max: 8 });
  await page.evaluate(() => window.stage.show(3, true));
  expect(await contexts()).toMatchObject({ live: 1, max: 8 });
  expect(await text(page, 3)).toBe("pane 3");
  expect(await errors(page)).toEqual([]);
});
