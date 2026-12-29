// Comments on the lines of a file, for tests: a change to write about, and what
// somebody who reads it finds there.

import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun, ReviewComment } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import type { Desk } from "./desk.ts";
import { drawerOf, onBranch, put } from "./drawer.ts";
import { Installed } from "./stand-ins.ts";
import { Run } from "./tools.ts";
import { expect, git, type Workspace } from "./workspace.ts";

const CART = `export function total(items: Item[]): number {
  let sum = 0;
  for (const item of items) {
    sum += item.price;
  }
  return sum;
}
`;
export const CART_NEW = CART.replace(
  "    sum += item.price;\n",
  "    sum += item.price * item.count;\n    log(item);\n",
);
const CARD = `export const redeem = (code: string) =>
  post("/redeem", { code });
`;
const CARD_NEW = CARD.replace(
  "{ code }",
  "{ code: code.trim() }, { retries: 3 }",
);

export interface Change {
  desk: Desk;
  /** The folder in which it is. */
  made: string;
  /** The id of that. */
  folder: string;
}

/**
 * Two files that have changed: `src/card.ts` and `src/cart.ts`. The second one has
 * `more` at its end now.
 */
export async function changeOfTwo(ws: Workspace, more = ""): Promise<Change> {
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, "src/cart.ts", CART);
    await put(main, "src/card.ts", CARD);
    await git(main, "add", "src");
    await git(main, "commit", "-q", "-m", "Second");
  });
  await put(made, "src/cart.ts", CART_NEW + more);
  await put(made, "src/card.ts", CARD_NEW);
  return { desk, made, folder: await folderOf(ws, desk) };
}

export async function folderOf(ws: Workspace, desk: Desk): Promise<string> {
  const { workspace } = await ws.call("project.get", { id: desk.project });
  return workspace.id;
}

/** What the engine has. */
export async function commentsIn(
  ws: Workspace,
  folder: string,
): Promise<ReviewComment[]> {
  return (await ws.call("review.list", { workspace_id: folder })).comments;
}
export const bodiesIn = async (ws: Workspace, folder: string) =>
  (await commentsIn(ws, folder)).map(({ body }) => body);

/** The text of a file, or what has changed in it. */
export const panelOf = (
  page: Page,
  name: string,
  what: "Changes in" | "Text of" = "Changes in",
): Locator =>
  page.getByRole("region", { name: `${what} ${name}`, exact: true });

/** The line in which this is. Of two that are the same, the last one. */
export const lineWith = (panel: Locator, text: string): Locator =>
  panel.locator(".view-line", { hasText: text }).last();
export const numberOf = (panel: Locator, text: string): Locator =>
  lineWith(panel, text).locator(".view-number");

/** Where somebody writes. */
export const fieldIn = (page: Page): Locator =>
  page.getByRole("textbox", { name: /^Comment on / });
/** The one that says this, below its lines. */
export const cardWith = (page: Page, text: string): Locator =>
  page.getByRole("article", { name: /^Comment on / }).filter({ hasText: text });

/** All of them, beside the text. */
export const listIn = (page: Page): Locator =>
  drawerOf(page).getByRole("region", { name: "Comments", exact: true });
/** As it reads, with one line for each comment or name of a group. */
export const listed = (page: Page): Promise<string[]> =>
  listIn(page)
    .locator(".review-group > p, .review-row")
    .evaluateAll((all) =>
      all.map((it) => {
        const parts = it.matches(".review-row") ? [...it.children] : [it];
        // Of a name that is cut in the middle, only what is read out.
        const said = parts.map((part) => {
          const copy = part.cloneNode(true) as Element;
          for (const drawn of copy.querySelectorAll("[aria-hidden]"))
            drawn.remove();
          const words = [...copy.childNodes].map((it) => it.textContent);
          return words.join(" ").replaceAll(/\s+/g, " ").trim();
        });
        return said.join(" | ");
      }),
    );

// Sending them ----------------------------------------------------------------------

/** The page with all of what goes. */
export const lookIn = (page: Page): Locator =>
  page.getByRole("dialog", { name: /^Send / });

/** What is written on it, with no regard to how it looks. */
export const wordsOf = async (look: Locator): Promise<string> =>
  (await look.locator(".send-text pre").allTextContents()).join("");

/** Press what sends it, once somebody had the time to look at it. */
export async function send(look: Locator, name = "Send"): Promise<void> {
  const button = look.getByRole("button", { name, exact: true });
  await expect(button).toHaveAttribute("data-ready", "true");
  await button.click();
}

/**
 * The next program of this run. A send ends the one that there was and starts
 * another one, in another terminal.
 */
export async function nextOf(ws: Workspace, run: Run): Promise<Run> {
  let next: CodingRun | undefined;
  await expect
    .poll(async () => {
      next = await ws.call("coding_run.get", { id: run.id });
      return next.terminal_id ?? run.terminal;
    })
    .not.toBe(run.terminal);
  return new Run(ws, next as CodingRun).ready();
}

/** What the program of a run was started with last. */
export async function gotBy(ws: Workspace, run: Run): Promise<string> {
  const { home } = new Installed(ws);
  const call = join(home, "tools", run.terminal, "call");
  const { argv } = JSON.parse(await readFile(call, "utf8"));
  // It tells of each byte as of one character.
  return Buffer.from(argv.at(-1), "latin1").toString("utf8");
}

/** Its turn is over, and nothing goes on beside it. */
export const finishes = (run: Run): Promise<void> =>
  run.fire("Stop", { background_tasks: [], session_crons: [] });

/** Counts what the hands of somebody do. Letters of what they write don't count. */
export class Hands {
  readonly #page: Page;
  clicks = 0;
  keys = 0;

  constructor(page: Page) {
    this.#page = page;
  }

  async click(what: Locator): Promise<void> {
    this.clicks++;
    await what.click();
  }
  async press(key: string): Promise<void> {
    this.keys++;
    await this.#page.keyboard.press(key);
  }
  async write(text: string): Promise<void> {
    await this.#page.keyboard.type(text);
  }
}
