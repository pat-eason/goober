// For tests of terminals as the user has them: how to open one, to type into it
// and to read what is on its screen.

import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type {
  Method,
  Outcome,
  Terminal,
  Versioned,
  WorkLayout,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { expect, type Goober, PROGRAMS } from "./goober.ts";

/** Nobody's own start-up files are run. The prompt is short and always there. */
export async function quietShell(goober: Goober): Promise<void> {
  for (const name of [".zshenv", ".zlogin"])
    await writeFile(join(goober.dir, "home", name), "");
  // Never empty: the Mac's own files would lead to what somebody has installed.
  await writeFile(join(goober.dir, "home/.zprofile"), PROGRAMS);
  await writeFile(join(goober.dir, "home/.zshrc"), "PS1='ready> '\n");
}

export async function call<T>(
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

export const tabs = (page: Page) => page.getByRole("tab");
/** The one that is seen, where there is one pane. */
export const pane = (page: Page) => page.locator(".terminal-pane:visible");
export const note = (page: Page) => pane(page).locator(".terminal-note");
export const field = (page: Page) =>
  pane(page).locator(".xterm-helper-textarea");
/** It is in the page only while it asks something. */
export const dialog = (page: Page) => page.locator("dialog");

/** What a screen reader finds on the screen of a terminal. */
export async function screenOf(pane: Locator): Promise<string> {
  const rows = pane.locator(".xterm-accessibility-tree > div");
  if ((await rows.count()) === 0) {
    const aloud = pane.getByRole("button", { name: /screen reader/ });
    if ((await aloud.getAttribute("aria-pressed")) === "true") return "";
    const page = pane.page();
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

export const screen = (page: Page) => screenOf(pane(page));

export const shows = (page: Page, text: string | RegExp) =>
  expect.poll(() => screen(page)).toMatch(text);

/** As a new tab, where there is one pane. */
export async function openShell(page: Page): Promise<void> {
  // Its keys do nothing until it is known what is open here.
  await expect(page.locator(".tab-bar").first()).toBeVisible();
  const before = await tabs(page).count();
  await page.keyboard.press("Meta+t");
  await expect(tabs(page)).toHaveCount(before + 1);
  await expect(field(page)).toBeFocused();
  await shows(page, /ready>/);
}

/** A program of its own in the home folder, with a tab in the first pane. */
export async function run(page: Page, line: string): Promise<string> {
  const before = await tabs(page).count();
  const argv = ["/bin/sh", "-c", line];
  const params = { argv, cols: 80, rows: 24 };
  const made = await call<Versioned<Terminal>>(page, "terminal.spawn", params);
  await take(page, made.value.id);
  await expect(tabs(page)).toHaveCount(before + 1);
  await tabs(page).last().click();
  await expect(field(page)).toBeFocused();
  return made.value.id;
}

/** Give a terminal of the home folder a tab, as another window would. */
export async function take(page: Page, ref: string): Promise<void> {
  const place = "home";
  const now = await call<WorkLayout>(page, "work_layout.get", { place });
  let { layout } = now;
  while ("split" in layout) layout = layout.split.a;
  const stack = layout.stack.id;
  const base_version = now.version;
  const params = { kind: "terminal", ref, place, stack, base_version };
  await call(page, "work_layout.take", params);
}

/** Writes what comes into the file `got`, byte for byte. */
export const RECORDER = `stty raw -echo; printf up; exec cat > "$HOME/got"`;
export const got = (goober: Goober, file = "got") =>
  readFile(join(goober.dir, "home", file), "utf8").catch(() => "");

export const paste = (page: Page, text: string) =>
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

const listed = async (page: Page) =>
  (await call<{ items: Terminal[] }>(page, "terminal.list")).items;

export const states = async (page: Page) =>
  (await listed(page)).map(({ state }) => state);

/**
 * Until all shells wait for a command and have nothing left to do. A prompt can
 * be read a moment earlier, and by then nobody can be sure of it.
 */
export async function atRest(page: Page): Promise<void> {
  const areIdle = async () => {
    const running = (await listed(page)).filter((it) => it.state === "running");
    const look = ({ id }: Terminal) =>
      call<Versioned<Terminal>>(page, "terminal.get", { id });
    const all = await Promise.all(running.map(look));
    return all.every(({ value }) => value.screen?.activity === "idle");
  };
  await expect.poll(areIdle).toBe(true);
}
