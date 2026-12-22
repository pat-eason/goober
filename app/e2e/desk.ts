// The work area of a session, for tests: what is in it, as a person who looks at
// it or listens to it finds it, and how to use it with the keys.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type {
  LayoutNode,
  LayoutStack,
  LayoutTab,
  WorkLayout,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { expect } from "./goober.ts";
import { quietShell, screenOf } from "./terminals.ts";
import { installTool } from "./tools.ts";
import type { Workspace } from "./workspace.ts";

/** Without the shell's own answer to the end of a line that is not one. */
const PROMPT = /ready>/;

export class Desk {
  readonly ws: Workspace;
  readonly project: string;
  readonly session: string;

  constructor(ws: Workspace, project: string, session: string) {
    this.ws = ws;
    this.project = project;
    this.session = session;
  }

  /** A project with one session in it, whose work area is on display. */
  static async open(ws: Workspace, title = "Payment step"): Promise<Desk> {
    await quietShell(ws.goober);
    await installTool(ws);
    const { margo } = await ws.onboard();
    const { project } = await ws.project([margo]);
    const { id: session } = await ws.call("session.create", {
      project_id: project,
      title,
    });
    const desk = new Desk(ws, project, session);
    await desk.show();
    return desk;
  }

  /** Another session of the same project, which nobody looks at yet. */
  async another(title: string): Promise<Desk> {
    const { id } = await this.ws.call("session.create", {
      project_id: this.project,
      title,
    });
    return new Desk(this.ws, this.project, id);
  }

  get page(): Page {
    return this.ws.page;
  }

  async show(): Promise<void> {
    await this.page.evaluate((hash) => {
      location.hash = hash;
    }, `#/projects/session/${this.session}`);
    await expect(this.tabs).not.toHaveCount(0);
  }

  // What is there -----------------------------------------------------------------

  readonly #in = (selector: string) => this.page.locator(selector);

  get tabs(): Locator {
    return this.page.getByRole("tab");
  }
  /** By what a screen reader says of it, from the start on. */
  tab(name: string): Locator {
    return this.page.getByRole("tab", { name });
  }
  /** The rows of tabs, from the left and from the top. */
  get rows(): Locator {
    return this.#in(".work-row");
  }
  /** What is in the tabs that are in front, in no order. */
  get panels(): Locator {
    return this.#in(".work-panel:not([hidden])");
  }
  /** The terminal that is called this. */
  terminal(name: string): Locator {
    const field = `.xterm-helper-textarea[aria-label="${name}"]`;
    return this.#in(`.terminal-pane:has(${field})`);
  }
  get dialog(): Locator {
    return this.#in("dialog");
  }
  get menu(): Locator {
    return this.#in(".work-popover");
  }
  get tip(): Locator {
    return this.page.getByRole("tooltip");
  }
  get toast(): Locator {
    return this.#in(".toast");
  }

  /**
   * Every pane with its tabs, as a screen reader says them, and in brackets the
   * one in front: `[Payment step, Session] | Terminal 1 [Terminal 2]`.
   */
  drawn(): Promise<string> {
    return this.page.evaluate(() =>
      [...document.querySelectorAll(".work-row")]
        .map((row) =>
          [...row.querySelectorAll('[role="tab"]')]
            .map((tab) => {
              const name = tab.getAttribute("aria-label");
              return tab.ariaSelected === "true" ? `[${name}]` : name;
            })
            .join(" "),
        )
        .join(" | "),
    );
  }
  async shows(picture: string): Promise<void> {
    await expect.poll(() => this.drawn()).toBe(picture);
  }

  async stored(): Promise<WorkLayout> {
    return this.ws.call("work_layout.get", { place: this.place });
  }
  /**
   * The same once the page shows it. The page is ahead of the engine after what
   * the user did, and behind it after what another client did.
   */
  async settled(): Promise<WorkLayout> {
    let found: WorkLayout | undefined;
    await expect(async () => {
      found = await this.stored();
      const stored = stacksIn(found.layout).map(({ tabs, active }) => ({
        tabs: tabs.map(({ id }) => id),
        front: active,
      }));
      expect(await this.#rowsDrawn()).toEqual(stored);
    }).toPass({ timeout: 10_000 });
    return found as WorkLayout;
  }
  /**
   * For each row, its tabs and the one in front. By their ids, because a tab that
   * was closed and opened again looks the same and is another one.
   */
  #rowsDrawn(): Promise<{ tabs: string[]; front: string | null }[]> {
    return this.rows.evaluateAll((rows) =>
      rows.map((row) => {
        const tabs = [...row.querySelectorAll<HTMLElement>(".tab")];
        const front = tabs.find((tab) => tab.matches("[data-front]"));
        return {
          tabs: tabs.map(({ dataset }) => dataset.tab ?? ""),
          front: front?.dataset.tab ?? null,
        };
      }),
    );
  }
  get place() {
    return { session: this.session };
  }

  /** What another window does. */
  async arrange(layout: LayoutNode): Promise<void> {
    const { version } = await this.stored();
    await this.ws.call("work_layout.set", {
      place: this.place,
      layout,
      base_version: version,
    });
  }

  // What the user does --------------------------------------------------------------

  press(...keys: string[]): Promise<void> {
    return keys.reduce(
      (before, key) => before.then(() => this.page.keyboard.press(key)),
      Promise.resolve(),
    );
  }

  /** A terminal with a shell that waits for a line. It has the keyboard. */
  async terminalBy(key: "Meta+t" | "Meta+d" | "Meta+Shift+d"): Promise<void> {
    const before = await this.tabs.count();
    await this.press(key);
    await expect(this.tabs).toHaveCount(before + 1);
    await this.isReady();
  }

  /** The terminal that has the keyboard. */
  get inUse(): Locator {
    return this.#in(".terminal-pane:has(.xterm-helper-textarea:focus)");
  }
  async isReady(): Promise<void> {
    await expect(this.inUse).toHaveCount(1);
    await expect.poll(() => screenOf(this.inUse)).toMatch(PROMPT);
  }
  async type(line: string): Promise<void> {
    await this.page.keyboard.type(`${line}\n`);
  }
  async reads(text: string | RegExp, at = this.inUse): Promise<void> {
    await expect.poll(() => screenOf(at)).toMatch(text);
  }

  /** The only program of the project that has no tab here gets one. */
  async takeAll(): Promise<void> {
    await this.#in(".tab-bar[data-in-use]")
      .getByRole("button", { name: "New tab" })
      .click();
    await this.menu
      .getByRole("group", { name: "Running elsewhere in this project" })
      .getByRole("menuitem")
      .click();
    await expect(this.menu).toHaveCount(0);
  }

  /** Choose something from the menu of the tab that is in use. */
  async choose(entry: string): Promise<void> {
    await this.#in(".tab-bar[data-in-use]")
      .getByRole("button", { name: "More for this tab" })
      .click();
    await this.menu.getByRole("menuitem", { name: entry }).click();
  }
  /** Move the tab in use, by what the choice of places calls it. */
  async moveTo(place: string): Promise<void> {
    await this.press("Meta+Alt+KeyM");
    await this.menu.getByRole("button", { name: place }).click();
    await expect(this.menu).toHaveCount(0);
  }
  /** What can be chosen there. */
  async places(): Promise<string[]> {
    await this.press("Meta+Alt+KeyM");
    const all = this.menu.getByRole("button");
    await expect(this.menu).toBeVisible();
    const names = await all.evaluateAll((buttons) =>
      buttons.map((it) => it.getAttribute("aria-label") ?? ""),
    );
    await this.press("Escape");
    return names;
  }

  // Programs -------------------------------------------------------------------------

  /** In the project, without a tab. `argv` runs as it is. */
  async spawn(...argv: string[]): Promise<string> {
    const params = { project_id: this.project, argv, cols: 80, rows: 24 };
    return (await this.ws.call("terminal.spawn", params)).id;
  }

  /** Put a script into the home folder, to be started by its name. */
  async script(name: string, text: string): Promise<string> {
    const path = join(this.ws.goober.dir, "home", name);
    await writeFile(path, text);
    return path;
  }
}

let last = 0;
/** Ids as the app makes them, but the same in each run. */
export const anId = (): string => `01${String(++last).padStart(24, "0")}`;

export const tabOf = (
  kind: LayoutTab["kind"],
  ref: string,
  flags: LayoutTab["flags"] = null,
): LayoutTab => ({ id: anId(), kind, ref, flags });

/** The panes of a layout, from the left and from the top. */
export const stacksIn = (layout: LayoutNode): LayoutStack[] =>
  "stack" in layout
    ? [layout.stack]
    : [layout.split.a, layout.split.b].flatMap(stacksIn);
export const tabsIn = (layout: LayoutNode): LayoutTab[] =>
  stacksIn(layout).flatMap(({ tabs }) => tabs);

export const paneOf = (...tabs: LayoutTab[]): LayoutNode => ({
  stack: { id: anId(), tabs, active: tabs[0]?.id ?? null },
});

export const splitOf = (
  direction: "row" | "column",
  a: LayoutNode,
  b: LayoutNode,
  ratio = 0.5,
): LayoutNode => ({ split: { id: anId(), direction, ratio, a, b } });

/** A session and one of its threads, as somebody who reads both has them. */
export async function sideBySide(
  ws: Workspace,
  session: string,
  thread: string,
): Promise<void> {
  const place = { session };
  const { version } = await ws.call("work_layout.get", { place });
  await ws.call("work_layout.set", {
    place,
    layout: splitOf(
      "row",
      paneOf(tabOf("session", session)),
      paneOf(tabOf("thread", thread)),
    ),
    base_version: version,
  });
  await ws.open("projects", "session", session, "thread", thread);
  await expect(ws.page.locator(".session-body > .talk")).toBeVisible();
  await expect(ws.page.locator(".thread")).toBeVisible();
}
