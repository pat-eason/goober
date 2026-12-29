// For tests of screens: an app with the engine whose providers are scripted, a
// way to put things into that engine, and what is the same for every screen.

import { execFile } from "node:child_process";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import { promisify } from "node:util";
import type { AgentReading, MessagePage } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { EngineClient } from "../../scripts/lib/engine-client.ts";
import { tempDir } from "../src/main/engine/testing/stub-engine.ts";
import type { Calls, KnownMethod } from "../src/preload/calls.ts";
import { test as base, expect, type Goober, TEST_ENGINE } from "./goober.ts";

type Values<M extends KnownMethod> = Calls[M]["result"] extends {
  value: infer T;
}
  ? T
  : Calls[M]["result"];

export class Workspace {
  readonly goober: Goober;
  /** Folders for projects. Not in the data directory, which takes none. */
  readonly folders: string;

  constructor(goober: Goober, folders: string) {
    this.goober = goober;
    this.folders = folders;
  }

  get page(): Page {
    return this.goober.page;
  }

  /** `engine` can only be something that starts that one. */
  async launch(engine = TEST_ENGINE): Promise<void> {
    // A shell that every Mac has. Its home is empty, so it reads nobody's files.
    const env = { SHELL: "/bin/zsh" };
    await this.goober.launch({ engine, env });
    await this.goober.connected();
    await this.#keepsKeysInMemory();
  }

  /**
   * Any other build has the Keychain of whoever runs this. Only the one with
   * scripted providers has none, so nothing goes on without them.
   */
  async #keepsKeysInMemory(): Promise<void> {
    const services = await this.page.evaluate(() => {
      const status = window.statuses.at(-1);
      return status?.state === "connected" ? status.services : [];
    });
    if (!services.includes("fake"))
      throw new Error("this engine would use the real Keychain");
  }

  /** Quit the app, end the engine, and start both again. */
  async restart(): Promise<void> {
    await this.goober.close();
    await this.goober.stopEngine();
    await this.launch();
  }

  /** Call the engine as another client, and fail when it refuses. */
  async call<M extends KnownMethod>(
    method: M,
    params: Calls[M]["params"],
  ): Promise<Values<M>> {
    const outcome = await this.goober.call(method, params);
    if ("error" in outcome)
      throw new Error(`${method}: ${JSON.stringify(outcome.error)}`);
    const result = outcome.result as object;
    return ("value" in result ? result.value : result) as Values<M>;
  }

  /** What the app sent to any provider so far. */
  async requests(): Promise<unknown[]> {
    return this.scripted(async (engine) => {
      const all: unknown[] = [];
      for (const provider of ["anthropic", "openai", "fireworks"]) {
        const sent = await engine.call("fake.requests", { provider });
        all.push(...(sent as unknown as unknown[]));
      }
      return all;
    });
  }

  /** Say what the next requests to the provider get. */
  async script(replies: object[], provider = "anthropic"): Promise<void> {
    await this.scripted((engine) =>
      engine.call("fake.script", { provider, replies }),
    );
  }

  /** Go on with the oldest reply that is `open`. */
  async more(reply: object, provider = "anthropic"): Promise<void> {
    await this.scripted((engine) =>
      engine.call("fake.more", { provider, ...reply }),
    );
  }

  /**
   * Agents on two providers, with keys and prices, and a session with both.
   * Margo is the one who answers by default.
   */
  async talk(
    title = "Payment step",
    reads?: AgentReading,
  ): Promise<{
    margo: string;
    finch: string;
    project: string;
    session: string;
  }> {
    const { margo } = await this.onboard();
    const provider = "fireworks";
    const model = "accounts/fireworks/models/any";
    await this.call("price.set", { provider, model, input: 1, output: 1 });
    const { agent } = await this.call("agent.create", {
      handle: "finch",
      name: "Finch",
      provider,
      model,
    });
    for (const provider of ["anthropic", "fireworks"])
      await this.call("secrets.set", { provider, key: "x" });
    const finch = agent.id;
    const { project } = await this.project([margo, finch], {}, reads);
    const { id: session } = await this.call("session.create", {
      project_id: project,
      title,
    });
    return { margo, finch, project, session };
  }

  /** The same after an agent has answered, so nothing is left to set up. */
  async answered(title?: string): ReturnType<Workspace["talk"]> {
    const talk = await this.talk(title);
    const { session: session_id } = talk;
    await this.script([{ text: ["Yes."] }]);
    await this.call("session.send_message", { session_id, text: "Hm?" });
    await this.quiet(session_id);
    return talk;
  }

  /** Until nothing is going on in this line of a session, and nothing waits. */
  async quiet(session_id: string, thread_id?: string): Promise<MessagePage> {
    let page: MessagePage | undefined;
    const line = thread_id ? { session_id, thread_id } : { session_id };
    await expect
      .poll(async () => {
        page = await this.call("message.list", line);
        return page.burst === null && page.waiting.length === 0;
      })
      .toBe(true);
    return page as MessagePage;
  }

  async scripted<T>(job: (engine: EngineClient) => Promise<T>): Promise<T> {
    const engine = await EngineClient.connect(this.goober.dir);
    try {
      return await job(engine);
    } finally {
      engine.close();
    }
  }

  /** As after the first run: both limits are chosen, and there is an agent. */
  async onboard(): Promise<{ margo: string }> {
    await this.call("limits.set", {
      burst_ask: { micro_usd: 2_000_000 },
      daily_stop: { micro_usd: 10_000_000 },
    });
    // The page hears of it a moment later, and sends whoever opens a session
    // before that to choose them.
    await expect(this.page.locator("footer")).toContainText("of $10");
    await this.call("profile.update", { name: "Robin", about: "About Robin." });
    const { agent } = await this.call("agent.create", {
      handle: "margo",
      name: "Margo",
      provider: "anthropic",
      model: "claude-opus-5-5",
      persona: "Asks what breaks.",
    });
    return { margo: agent.id };
  }

  async folder(name: string): Promise<string> {
    const path = join(this.folders, name);
    await mkdir(path, { recursive: true });
    return path;
  }

  /** A channel with one project in it. */
  async project(
    agents: string[] = [],
    names: { channel?: string; project?: string; folder?: string } = {},
    // One that was never asked is asked above the field, in the way of most tests.
    reads: AgentReading = "off",
  ): Promise<{ channel: string; project: string }> {
    const { id: channel } = await this.call("channel.create", {
      name: names.channel ?? "Growth",
      agents,
    });
    const path = await this.folder(names.folder ?? "shop");
    const { id: project } = await this.call("project.create", {
      ...(reads === "not_told" ? {} : { agent_reading: reads === "on" }),
      channel_id: channel,
      name: names.project ?? "checkout",
      workspace: { kind: "folder", path },
    });
    return { channel, project };
  }

  /** Go to an address, and wait until it is there. */
  async open(...parts: string[]): Promise<void> {
    const hash = `#/${parts.map(encodeURIComponent).join("/")}`;
    await this.page.evaluate(async (hash) => {
      if (location.hash === hash) return;
      const changed = new Promise((resolve) =>
        window.addEventListener("hashchange", () => setTimeout(resolve), {
          once: true,
        }),
      );
      location.hash = hash;
      // The app has drawn the screen by then, so the old one is gone.
      await changed;
    }, hash);
    await expect(this.page.locator("main h1")).toBeVisible();
  }

  /**
   * Send a message from the box that begins a session. What answers it needs a
   * key by the time that screen opens. The id of the session.
   */
  async begin(text = "Where do we start?"): Promise<string> {
    await this.page.locator(".home-card textarea").fill(text);
    await this.page.getByRole("button", { name: "Start" }).click();
    return this.begun();
  }

  /** The session that has begun, once its first message is with the engine. */
  async begun(): Promise<string> {
    const hash = () => this.page.evaluate(() => location.hash);
    await expect.poll(hash).toMatch(/^#\/projects\/session\/./);
    const session_id = (await hash()).split("/").at(-1) as string;
    // The address is there before the page is, and that before the message.
    const said = async () =>
      (await this.call("message.list", { session_id })).messages.length;
    await expect.poll(said).toBeGreaterThan(0);
    await expect(this.page.locator("[data-unsent]")).toHaveCount(0);
    return session_id;
  }

  /** What the dialog of the system answers from now on, and what it was asked. */
  async folderDialog(answer: string | null): Promise<() => Promise<object[]>> {
    await this.goober.app.evaluate(({ dialog, BrowserWindow }, answer) => {
      const asked: object[] = [];
      Object.assign(globalThis, { asked });
      dialog.showOpenDialog = (async (window: unknown, options: object) => {
        const ours = BrowserWindow.getAllWindows()[0] === window;
        asked.push({ ours, ...options });
        return {
          canceled: answer === null,
          filePaths: answer === null ? [] : [answer],
        };
      }) as typeof dialog.showOpenDialog;
    }, answer);
    return () =>
      this.goober.app.evaluate(
        () => (globalThis as unknown as { asked: object[] }).asked,
      );
  }
}

/** Give the window another size. Resolves when the page has it too. */
export async function toSize(
  ws: Workspace,
  width: number,
  height: number,
): Promise<void> {
  await ws.goober.app.evaluate(
    ({ BrowserWindow }, [width, height]) =>
      BrowserWindow.getAllWindows()[0]?.setContentSize(width, height),
    [width, height] as const,
  );
  await expect
    .poll(() => ws.page.evaluate(() => [innerWidth, innerHeight]))
    .toEqual([width, height]);
}

/** Run git in a folder, with nothing of the settings of whoever runs the tests. */
export async function git(folder: string, ...args: string[]): Promise<string> {
  const env = {
    PATH: "/usr/bin:/bin",
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_CONFIG_NOSYSTEM: "1",
  };
  const who = ["-c", "user.name=Robin", "-c", "user.email=robin@example.com"];
  const all = ["-C", folder, ...who, ...args];
  const { stdout } = await promisify(execFile)("git", all, { env });
  return stdout.trim();
}

/** A checkout with one commit, and a file that git ignores. Goober has it not. */
export async function checkout(ws: Workspace, name: string): Promise<string> {
  const folder = await ws.folder(name);
  await git(folder, "init", "-q", "-b", "main");
  await writeFile(join(folder, ".gitignore"), ".env\nnode_modules/\n");
  await writeFile(join(folder, "page.txt"), "one\n");
  await writeFile(join(folder, ".env"), "PORT=1\n");
  await git(folder, "add", ".gitignore", "page.txt");
  await git(folder, "commit", "-q", "-m", "First");
  return folder;
}

const axe = createRequire(import.meta.url).resolve("axe-core/axe.min.js");

/** What axe finds on the screen as it is now. */
export async function violations(page: Page): Promise<unknown[]> {
  const there = await page.evaluate(() => "axe" in window);
  if (!there) await page.evaluate(await readFile(axe, "utf8"));
  return page.evaluate(async () => {
    const { axe } = window as unknown as {
      axe: {
        run(): Promise<{
          violations: {
            id: string;
            impact: string;
            nodes: { html: string }[];
          }[];
        }>;
      };
    };
    // Halfway through a change of color nothing has its contrast.
    const ends = document
      .getAnimations()
      .filter((it) => it.effect?.getComputedTiming().endTime !== Infinity)
      .map((it) => it.finished.catch(() => undefined));
    await Promise.all(ends);
    const { violations } = await axe.run();
    return violations.map(({ id, impact, nodes }) => [
      id,
      impact,
      nodes.map(({ html }) => html),
    ]);
  });
}

/**
 * Press Tab from the top until it starts over, and compare with everything on
 * the screen that can be used. Radio buttons of one set share a stop.
 */
export async function expectReachable(page: Page): Promise<void> {
  // Going around scrolls, and a button can come with that once Tab is past its
  // place. What the status bar says of today comes with an answer of the engine,
  // maybe halfway. Both have to be there for whoever goes around again.
  if ((await unreachable(page)).length > 0)
    expect(await unreachable(page)).toEqual([]);
}

async function unreachable(page: Page): Promise<string[]> {
  await page.evaluate(() => {
    const top = document.createElement("button");
    top.id = "top";
    document.body.prepend(top);
    top.focus();
  });
  const name = () =>
    page.evaluate(() => {
      const at = document.activeElement as HTMLElement;
      if (at.id === "top" || at === document.body) return undefined;
      const { outlineStyle } = getComputedStyle(at);
      // A link whose line leads there as a whole has its outline around that.
      const ofAll = getComputedStyle(at, "::after").outlineStyle;
      const around = at.closest(
        ".swatch, .icon-choice, .talk-end, .home-card, .palette, .modes label",
      );
      const seen =
        outlineStyle !== "none" ||
        ofAll !== "none" ||
        (around !== null && getComputedStyle(around).outlineStyle !== "none");
      at.dataset.reached = String(seen);
      const crumb = at.closest(".top-bar") && at.getAttribute("href");
      if (seen && crumb) {
        const top = document.querySelector<HTMLElement>("#top");
        if (top) top.dataset.crumbs = `${top.dataset.crumbs ?? ""} ${crumb}`;
      }
      return true;
    });
  for (let presses = 0; presses < 300; presses++) {
    await page.keyboard.press("Tab");
    if ((await name()) === undefined) break;
  }
  const left = await page.evaluate(() => {
    const top = document.querySelector<HTMLElement>("#top");
    const crumbs = top?.dataset.crumbs?.split(" ") ?? [];
    top?.remove();
    const all = document.querySelectorAll<HTMLElement>(
      "a[href], button, input, select, textarea",
    );
    const missed: string[] = [];
    for (const each of all) {
      const { reached } = each.dataset;
      delete each.dataset.reached;
      const seen = each.checkVisibility({ visibilityProperty: true });
      if (each.matches(":disabled") || !seen) continue;
      if (reached === "true") continue;
      // A tree is one stop, and so is a row of tabs. The arrows lead from one to
      // the next.
      if (each.matches(':is([role="treeitem"], [role="tab"])[tabindex="-1"]'))
        continue;
      // Only for the mouse. Each has a key, which is in the manual.
      if (each.matches('[aria-hidden="true"][tabindex="-1"]')) continue;
      // The top bar is drawn again for each pane that Tab gets to.
      if (
        each.closest(".top-bar") &&
        crumbs.includes(each.getAttribute("href") ?? "")
      )
        continue;
      if (each instanceof HTMLInputElement && each.type === "radio") {
        // One of its set is enough. It is the one that is chosen.
        if (!each.checked) continue;
      }
      missed.push(`${reached ?? "not reached"}: ${each.outerHTML}`);
    }
    return missed;
  });
  return left;
}

export const test = base.extend<{ ws: Workspace }>({
  ws: async ({ goober }, use) => {
    const folders = await tempDir();
    const ws = new Workspace(goober, folders);
    await ws.launch();
    await use(ws);
    await rm(folders, { recursive: true, force: true, maxRetries: 5 });
  },
});
export { expect };
