// The coding tools in the app: what it finds, what it says about it, and what a
// user has to trust by hand. Nothing here is found or started but the stand-ins.

import { execFile } from "node:child_process";
import { constants } from "node:fs";
import {
  chmod,
  copyFile,
  mkdir,
  open,
  readdir,
  readFile,
  stat,
  writeFile,
} from "node:fs/promises";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import type { CodingRun, CodingToolHooks } from "@goober/protocol";
import type { Page } from "@playwright/test";
import type { Runnable } from "../src/renderer/tools/names.ts";
import { TEST_ENGINE } from "./goober.ts";
import { Installed } from "./stand-ins.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const NAMES = { claude: "Claude Code", codex: "Codex" };
const card = (page: Page, tool: Runnable) =>
  page.locator(`[data-tool="${tool}"]`);
const answer = (page: Page) => page.locator(".tool-answer");
const where = (page: Page, tool: Runnable) =>
  page.getByLabel(`Where ${NAMES[tool]} is`);
const press = (page: Page, name: string, tool: Runnable) =>
  page.getByRole("button", { name: `${name}: ${NAMES[tool]}` }).click();
/** As when the user has been in another app. */
const comeBack = (page: Page) =>
  page.evaluate(() => window.dispatchEvent(new Event("focus")));
const picker = (page: Page) => page.getByLabel("Coding tool for new builds");

async function toTools(ws: Workspace): Promise<Installed> {
  await ws.onboard();
  await ws.open("settings", "tools");
  return new Installed(ws);
}

test("tools_screen: neither is there, then one, then both, without a restart", async ({
  ws,
}) => {
  const mac = await toTools(ws);
  const { page } = ws;
  await expect(answer(page)).toHaveText(
    "You don't have one yet. You can talk with your agents without one.",
  );
  for (const tool of ["claude", "codex"] as const) {
    await expect(card(page, tool)).toContainText("Not found on this Mac");
    // It is no fault, so nothing is marked as one.
    await expect(card(page, tool).getByRole("alert")).toHaveCount(0);
  }
  // Only the one that is chosen can be, and it stays chosen.
  await expect(page.getByRole("radio")).toHaveCount(1);
  await expect(page.getByRole("radio")).toBeChecked();

  // Codex is installed while Goober is open.
  await mac.install("codex", { version: "codex-cli 0.181.0" });
  await expect(async () => {
    await comeBack(page);
    await expect(card(page, "codex")).toContainText("0.181.0", {
      timeout: 2_000,
    });
  }).toPass();
  await expect(card(page, "codex")).toContainText(mac.place("codex"));
  await expect(answer(page)).toHaveText(
    "Codex is ready. New builds are still set to Claude Code, which isn't here. Choose Codex to build with it.",
  );
  await page.getByRole("radio", { name: "Codex" }).click();
  await expect(answer(page)).toHaveText(
    "Codex is ready, and new builds use it.",
  );
  await expect
    .poll(() => ws.call("settings.get", { keys: ["tools.build_with"] }))
    .toEqual({ "tools.build_with": "codex" });

  await mac.install("claude");
  await press(page, "Check again", "claude");
  await expect(answer(page)).toHaveText(
    "Both are ready. New builds use Codex, unless a project says otherwise.",
  );
});

test("tools_screen: one that is too old says what is needed, and an update is seen", async ({
  ws,
}) => {
  await new Installed(ws).install("codex", { version: "codex-cli 0.150.0" });
  const mac = await toTools(ws);
  const { page } = ws;
  await expect(card(page, "codex")).toContainText(
    "Goober needs 0.179.0 or newer. Update it the way you installed it, then check again.",
  );
  await expect(page.getByRole("radio", { name: "Codex" })).toHaveCount(0);
  await mac.install("codex", { version: "codex-cli 0.181.0" });
  await press(page, "Check again", "codex");
  await expect(card(page, "codex")).toContainText("0.181.0");
  await expect(page.getByRole("radio", { name: "Codex" })).toBeVisible();
});

test("tools_path: a tool in an odd place, by the keys alone", async ({
  ws,
}) => {
  await ws.onboard();
  const mac = new Installed(ws);
  const { page } = ws;
  await toSize(ws, 860, 600);
  await page.keyboard.press("Meta+k");
  await page.keyboard.type("where codex is");
  await expect(page.getByRole("option").first()).toContainText(
    "Where Codex is",
  );
  await page.keyboard.press("Enter");
  const field = where(page, "codex");
  await expect(field).toBeFocused();

  const refused = async (path: string, why: string | RegExp) => {
    await page.keyboard.press("Meta+a");
    await page.keyboard.type(path);
    await page.keyboard.press("Enter");
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("Not saved.");
    await expect(alert).toContainText(why);
    // What was typed is there to be corrected, and why is in view.
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(path);
    await expect(alert).toBeInViewport({ ratio: 0.95 });
    await expect(
      page.getByRole("button", { name: "Use this path" }),
    ).toBeInViewport({ ratio: 0.95 });
    // The next one brings words of its own.
    await page.keyboard.press("End");
    await page.keyboard.type("x");
    await expect(alert).toHaveCount(0);
  };
  const folder = join(mac.home, `my "tools"`);
  await mkdir(join(folder, "codex"), { recursive: true });
  await writeFile(join(folder, "codex.txt"), "no program");
  await refused("codex", "It begins with /");
  await refused(`'${folder}/codex'`, "no quotes around it");
  await refused(join(folder, "codex"), "folder");
  await refused(join(folder, "codex.txt"), "isn't a program");
  await refused(join(folder, "codex-gone"), "nothing at this path");
  await refused("/bin/sh", "isn't named like the tool's own program");

  // Nothing of that was stored.
  const stored = () => ws.call("settings.get", { keys: ["tools.codex.path"] });
  expect(await stored()).toEqual({ "tools.codex.path": null });

  const at = join(mac.home, `my "tools"/it's; true/codex`);
  await mac.install("codex", { at });
  await page.keyboard.press("Meta+a");
  await page.keyboard.type(at);
  await page.keyboard.press("Enter");
  await expect(card(page, "codex")).toContainText(`${at}, the path you gave`);
  await expect(card(page, "codex")).toContainText("0.179.0");
  // The field has gone, and whoever goes on with Tab is still in this place.
  await expect(card(page, "codex").locator(":focus")).toHaveCount(1);

  // It goes away, and Goober says where it was looked for.
  await mac.remove(at);
  await press(page, "Check again", "codex");
  await expect(card(page, "codex")).toContainText(
    `Not found on this Mac, and also not at ${at}`,
  );
  await press(page, "Correct the path", "codex");
  await expect(where(page, "codex")).toHaveValue(at);
  await page.getByRole("button", { name: "Forget this path" }).click();
  await expect(card(page, "codex")).toContainText("Not found on this Mac");
  await expect(card(page, "codex")).not.toContainText("also not at");
  await expect.poll(stored).toEqual({ "tools.codex.path": null });
});

test("tools_path: an empty path and Escape leave the old one as it is", async ({
  ws,
}) => {
  const mac = new Installed(ws);
  const at = await mac.install("codex", {
    at: join(mac.home, "elsewhere/codex"),
  });
  await ws.call("coding_tool.set_path", { tool: "codex", path: at });
  await toTools(ws);
  const { page } = ws;
  await press(page, "Change the path", "codex");
  await where(page, "codex").fill("");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("Enter the path first.");
  await page.keyboard.press("Escape");
  await expect(where(page, "codex")).toHaveCount(0);
  await expect(card(page, "codex")).toContainText(at);
  expect(await ws.call("settings.get", { keys: ["tools.codex.path"] })).toEqual(
    { "tools.codex.path": at },
  );

  // Once the shell finds one, that counts, and the page says so.
  await mac.install("codex");
  await press(page, "Check again", "codex");
  await expect(card(page, "codex")).toContainText(
    `You also gave a path, ${at}. Goober uses it only when your terminal doesn't find Codex.`,
  );
});

test("tools_wait: nothing moves when the answer comes, and a long wait says so", async ({
  ws,
}) => {
  test.slow();
  const mac = new Installed(ws);
  // A shell that takes its time: until there is a file.
  const go = join(mac.home, "go");
  await mac.shell(`while [ ! -e "$HOME/go" ]; do /bin/sleep 0.05; done`);
  await mac.install("codex");
  await ws.onboard();
  const { page } = ws;
  const places = () =>
    page.evaluate(() =>
      [
        ...document.querySelectorAll(
          '.tool, .tool h2, .tool-again, [data-setting-id="tools.warn_above"]',
        ),
      ].flatMap((each) => {
        const { x, y } = each.getBoundingClientRect();
        return [x, y];
      }),
    );
  const scale = () =>
    page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue(
        "--text-scale",
      ),
    );
  for (const [width, height, size] of [
    [1200, 820, 14],
    [860, 600, 18],
  ] as const) {
    await toSize(ws, width, height);
    await ws.call("settings.set", { key: "look.size", value: size });
    await expect.poll(async () => Number(await scale())).toBe(size / 14);
    await ws.open("settings", "tools");
    await expect(answer(page)).toHaveText("Looking for your coding tools.");
    if (size === 14)
      await expect(page.getByText("takes longer than usual")).toHaveCount(2);
    const before = await places();
    expect(before).toHaveLength(14);
    await writeFile(go, "");
    await expect(answer(page)).toContainText("Codex is ready");
    // Less than a point is the rounding of a line of text.
    const after = await places();
    const moved = after.map((to, index) => Math.abs(to - (before[index] ?? 0)));
    expect(Math.max(...moved), `${width}, text ${size}`).toBeLessThan(1);
    await mac.remove(go);
    // For the next round, nothing is known.
    await page.reload();
    await ws.goober.connected();
  }
});

test("tools_wait: a login shell that hangs is what the page speaks of", async ({
  ws,
}) => {
  test.slow();
  const mac = new Installed(ws);
  await mac.install("codex");
  await mac.shell("exec /bin/sleep 600");
  await toTools(ws);
  const { page } = ws;
  await expect(answer(page)).toHaveText(
    "Goober couldn't look for your coding tools.",
  );
  await expect(card(page, "codex")).toContainText(
    "Your login shell didn't finish starting. Open a new terminal to see why, then check again.",
  );
  await expect(card(page, "codex")).not.toContainText("Not found");
  // It is in order again.
  await mac.shell("");
  await press(page, "Check again", "codex");
  await expect(card(page, "codex")).toContainText("0.179.0");
});

test("tools_wait: whoever only comes by starts nothing again", async ({
  ws,
}) => {
  const mac = new Installed(ws);
  await mac.install("claude");
  await mac.install("codex");
  await toTools(ws);
  const { project } = await ws.project();
  const { page } = ws;
  await expect(answer(page)).toContainText("Both are ready");
  expect(await mac.asked()).toBe(2);
  for (const place of [
    ["settings", "you"],
    ["settings", "tools"],
    ["projects", "project", project, "settings"],
    ["settings", "tools", "reporting"],
    ["settings", "tools"],
  ]) {
    await ws.open(...place);
    await comeBack(page);
  }
  await expect(answer(page)).toContainText("Both are ready");
  // Once more on purpose: had anything else asked, there would be more.
  await press(page, "Check again", "codex");
  await expect.poll(() => mac.asked()).toBeGreaterThan(2);
  await expect(card(page, "codex")).toContainText("0.179.0");
  expect(await mac.asked()).toBe(3);
});

test("tools_screen_picker: a project offers what is there, and says when its tool is gone", async ({
  ws,
}) => {
  const mac = new Installed(ws);
  await mac.install("codex");
  await ws.onboard();
  const { project } = await ws.project();
  const { page } = ws;
  const options = () => picker(page).locator("option").allTextContents();
  await ws.open("projects", "project", project, "settings");
  await expect
    .poll(options)
    .toEqual(["Claude Code, from Settings (not found)", "Codex"]);
  await expect(page.locator("main")).toContainText(
    "Claude Code isn't on this Mac, so nothing can be built here yet. Choose another one.",
  );
  await picker(page).selectOption("codex");
  await expect(page.locator("main")).toContainText("Codex 0.179.0 is ready.");
  await expect
    .poll(
      async () => (await ws.call("project.get", { id: project })).coding_tool,
    )
    .toBe("codex");

  // It is gone. The project still has it, and that is what the list says.
  await mac.remove(mac.place("codex"));
  await mac.install("claude");
  await page.getByRole("link", { name: "Your coding tools" }).click();
  await press(page, "Check again", "codex");
  await expect(card(page, "codex")).toContainText("Not found");
  await press(page, "Check again", "claude");
  await expect(card(page, "claude")).toContainText("2.");
  await ws.open("projects", "project", project, "settings");
  await expect
    .poll(options)
    .toEqual([
      "Claude Code, from Settings",
      "Claude Code",
      "Codex (not found)",
    ]);
  await expect(picker(page)).toHaveValue("codex");
  await expect(page.locator("main")).toContainText(
    "Codex isn't on this Mac, so nothing can be built here yet. Choose another one.",
  );

  // One that Goober can't start is kept as well, and not offered to others.
  await ws.call("project.update", { id: project, coding_tool: "opencode" });
  await expect
    .poll(options)
    .toEqual([
      "Claude Code, from Settings",
      "Claude Code",
      "opencode (can't be started)",
    ]);
});

test("codex_project_config_shown: a project with settings of its own says so, and no more", async ({
  ws,
}) => {
  await new Installed(ws).install("codex");
  await ws.onboard();
  const { project } = await ws.project([], { folder: "shop" });
  const { project: plain } = await ws.project([], {
    channel: "Platform",
    project: "plain",
    folder: "plain",
  });
  const own = join(ws.folders, "shop/.codex");
  await mkdir(own);
  // One that would like to be taken for Goober's.
  const command = "'/opt/goober-hook' --tool codex Stop; echo pwned";
  await writeFile(
    join(own, "hooks.json"),
    JSON.stringify({ hooks: { Stop: [{ name: "goober", command }] } }),
  );
  for (const id of [project, plain])
    await ws.call("project.update", { id, coding_tool: "codex" });
  const { page } = ws;
  const notice = page.getByRole("note");
  await ws.open("projects", "project", project, "settings");
  await expect(notice).toContainText(
    "This project has its own Codex settings.",
  );
  await expect(notice).toContainText("shop/.codex");
  await expect(notice).toContainText("Goober hasn't opened them.");
  // Nothing of what is in them, and no word on whether they are good.
  await expect(notice).not.toContainText(/goober-hook|pwned|Stop|careful|risk/);
  expect(await violations(page)).toEqual([]);

  await ws.open("projects", "project", plain, "settings");
  await expect(page.locator("main")).toContainText("Codex 0.179.0 is ready.");
  await expect(notice).toHaveCount(0);

  // It is about the tool that builds there.
  await ws.open("projects", "project", project, "settings");
  await expect(notice).toHaveCount(1);
  await ws.call("project.update", { id: project, coding_tool: "claude" });
  await expect(notice).toHaveCount(0);
});

/** Everything in a folder, with what changes when somebody writes to it. */
async function contentsOf(folder: string): Promise<string[]> {
  const all = await readdir(folder, { recursive: true });
  const each = all.map(async (path) => {
    const { size, mtimeMs, mode } = await stat(join(folder, path));
    return `${path} ${size} ${mtimeMs} ${mode}`;
  });
  return (await Promise.all(each)).sort();
}

/**
 * Pipes in the place of files that nobody is to open. Whoever opens one to read
 * it waits there, and that shows. The time a file was read last says nothing: a
 * Mac can have a program that looks through each new file.
 */
class Traps {
  readonly #paths: string[] = [];

  async set(path: string): Promise<string> {
    await mkdir(dirname(path), { recursive: true });
    await promisify(execFile)("/usr/bin/mkfifo", [path]);
    this.#paths.push(path);
    return path;
  }

  /** Those with a reader. It is let go. */
  async sprung(): Promise<string[]> {
    const { O_NONBLOCK, O_WRONLY } = constants;
    const sprung: string[] = [];
    for (const path of this.#paths)
      try {
        await (await open(path, O_WRONLY | O_NONBLOCK)).close();
        sprung.push(path);
      } catch (error) {
        // That is: nobody reads it.
        if ((error as NodeJS.ErrnoException).code !== "ENXIO") throw error;
      }
    return sprung;
  }
}

test("codex_trust_guide: the page shows what the tool is really given, and does nothing", async ({
  ws,
}) => {
  const { goober } = ws;
  await goober.close();
  await goober.stopEngine();
  const mac = new Installed(ws);
  await mac.install("codex");

  // Everything that is started by name, and the shell, leaves a line.
  const started = join(mac.home, "started");
  const spies = join(mac.home, "spies");
  await mkdir(spies);
  const spy = async (name: string, real: string) => {
    const path = join(spies, name);
    const line = `echo '${name}' >> '${started}'`;
    await writeFile(path, `#!/bin/sh\n${line}\nexec ${real} "$@"\n`);
    await chmod(path, 0o755);
  };
  await spy("zsh", "/bin/zsh");
  await spy("git", "/usr/bin/git");
  // These leave a line and do nothing else, also not to the real clipboard.
  for (const name of ["codex", "claude", "goober-hook"])
    await spy(name, "/usr/bin/false");
  for (const name of ["open", "osascript", "pbcopy"])
    await spy(name, "/usr/bin/false");

  // The engine is in a folder with a space, a quote and more in its name.
  const place = join(ws.folders, `it's a "new" $HOME`);
  await mkdir(place);
  const engine = join(place, "goober-engine-copy");
  await copyFile(TEST_ENGINE, engine);
  // What the hooks run is beside it. Nothing here gets as far as that.
  await writeFile(join(place, "goober-hook"), "#!/bin/sh\n", { mode: 0o755 });
  const env = { SHELL: join(spies, "zsh"), PATH: `${spies}:/usr/bin:/bin` };
  await goober.launch({ engine, env });
  await goober.connected();
  await ws.onboard();
  const { project } = await ws.project([], { folder: "shop" });
  const { page } = ws;

  // What the page leaves alone.
  const traps = new Traps();
  const config = await traps.set(join(mac.home, ".codex/config.toml"));
  await traps.set(join(mac.home, ".codex/hooks.json"));
  // The file with the settings has a check of its own: no code may name it.
  await traps.set(join(mac.home, ".claude/notes.json"));
  await traps.set(join(ws.folders, "shop/.codex/config.toml"));
  await traps.set(join(ws.folders, "shop/.codex/hooks.json"));
  await page.evaluate(() => {
    const copies: string[] = [];
    Object.assign(window, { copies });
    // The clipboard of whoever runs this stays as it is.
    document.execCommand = (command) => {
      copies.push(`${command}: ${getSelection()?.toString()}`);
      return true;
    };
  });
  const copies = () =>
    page.evaluate(() => (window as unknown as { copies: string[] }).copies);

  // The settings look for the tools, and after that nothing is started.
  await ws.open("settings", "tools");
  await expect(answer(page)).toContainText("Codex is ready");
  await expect(card(page, "codex")).toContainText("Not yet. You allow it once");
  const lines = () => readFile(started, "utf8");
  const before = await lines();
  expect(before).toContain("zsh");
  const files = [await contentsOf(mac.home), await contentsOf(ws.folders)];

  await page.getByRole("link", { name: "Turn on reporting" }).click();
  await expect(page.locator("main h1")).toHaveText(
    "Let Codex tell Goober when it needs you",
  );
  const main = page.locator("main");
  await expect(main).toContainText(
    "Trust only the six whose command starts with ...goober-hook' --tool codex. Others come from this project or your own settings.",
  );
  await expect(main).toContainText(
    "Codex reports nothing before your first message.",
  );
  await expect(main).toContainText(
    "If you trust the six while a run is going, that counts fully from the next start.",
  );
  const shown = await page
    .locator("code[data-event]")
    .evaluateAll((all) =>
      all.map((each) => [
        (each as HTMLElement).dataset.event,
        each.textContent,
      ]),
    );
  expect(shown).toHaveLength(6);
  const about = (await main.innerText())
    .split(/[.?!]\s|\n/)
    .filter((sentence) => /\btrust/i.test(sentence));
  expect(about.length).toBeGreaterThan(2);
  for (const sentence of about)
    expect(sentence).not.toMatch(/\b(all|every|always)\b|folder|bypass/i);

  // The lines for somebody who adds them, and a copy only when it is asked for.
  await page.locator("summary").click();
  const byHand = page.getByLabel("Lines to add");
  await expect(byHand).not.toBeEditable();
  expect(await copies()).toEqual([]);
  await page.getByRole("button", { name: "Copy the lines" }).click();
  await expect(main).toContainText("Copied.");
  expect(await copies()).toEqual([`copy: ${await byHand.inputValue()}`]);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  expect(await lines()).toBe(before);
  expect([await contentsOf(mac.home), await contentsOf(ws.folders)]).toEqual(
    files,
  );
  expect(await traps.sprung()).toEqual([]);
  // And had somebody opened one, that would have shown.
  const reader = execFile("/bin/cat", [config]);
  await expect.poll(() => traps.sprung()).toEqual([config]);
  await expect.poll(() => reader.exitCode).toBe(0);

  // What a run is given is what the page has shown, letter for letter.
  await ws.call("project.update", { id: project, coding_tool: "codex" });
  const size = { cols: 80, rows: 24 };
  const outcome = await goober.call("coding_run.start", {
    project_id: project,
    ...size,
  });
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { value: run } = outcome.result as { value: CodingRun };
  const call = join(mac.home, "tools", run.terminal_id as string, "call");
  await expect(async () => {
    const given = JSON.parse(await readFile(call, "utf8"));
    expect(Object.fromEntries(shown)).toEqual(given.hooks);
  }).toPass({ timeout: 30_000 });
  for (const [event, command] of shown)
    expect(command).toMatch(
      new RegExp(`^'.*/goober-hook' --tool codex ${event}$`),
    );
  // With nothing trusted, it had nothing to say.
  await ws.open("settings", "tools");
  await expect(card(page, "codex")).toContainText(
    "Your last run reported nothing. Goober only knew that it was running.",
  );
  await page.getByRole("link", { name: "Turn on reporting" }).click();
  await expect(main).toContainText(
    "Your last run with Codex reported nothing. If you sent it a message, the commands below aren't trusted yet.",
  );
  const { begins } = (await ws.call("coding_tool.hooks", {
    tool: "codex",
  })) as CodingToolHooks;
  expect(shown.every(([, command]) => command?.startsWith(`${begins} `))).toBe(
    true,
  );
});

test("models_and_keys_section: it holds what pays for chat, and the pickers have two tools", async ({
  ws,
}) => {
  const mac = new Installed(ws);
  await mac.install("claude");
  await mac.install("codex");
  await ws.onboard();
  const { project } = await ws.project();
  const { page } = ws;
  await ws.open("settings", "keys");
  await expect(page.locator("main h1")).toHaveText("Models and keys");
  const nav = page.getByRole("navigation", { name: "Settings" });
  await expect(nav.getByRole("link", { name: "Models and keys" })).toHaveCount(
    1,
  );
  await expect(nav).not.toContainText("API keys");
  await expect(page.locator("main")).not.toContainText("API keys");
  for (const part of ["Anthropic", "OpenAI", "Fireworks", "LiteLLM"])
    await expect(page.locator("main")).toContainText(part);
  // Its models come once there is an address: see litellm.spec.ts.
  await page.getByRole("link", { name: "Open LiteLLM" }).click();
  await expect(page.getByLabel("Address", { exact: true })).toBeVisible();

  await ws.open("settings", "tools");
  await expect(page.locator("[data-tool] h2")).toHaveText([
    NAMES.claude,
    NAMES.codex,
  ]);
  await ws.open("projects", "project", project, "settings");
  await expect(picker(page).locator("option")).toHaveText([
    "Claude Code, from Settings",
    NAMES.claude,
    NAMES.codex,
  ]);
});

test("a11y: the tools and the page about trust, in each look and the smallest window", async ({
  ws,
}) => {
  test.slow();
  const mac = await toTools(ws);
  await mac.install("codex");
  const { page } = ws;
  await press(page, "Check again", "codex");
  await expect(answer(page)).toContainText("Codex is ready");
  await toSize(ws, 860, 600);
  for (const [palette, size] of [
    ["charcoal", 14],
    ["paper", 18],
    ["high_contrast", 18],
  ] as const) {
    await ws.call("settings.set", { key: "look.palette", value: palette });
    await ws.call("settings.set", { key: "look.size", value: size });
    await ws.open("settings", "tools");
    await expect(answer(page)).toContainText("Codex is ready");
    expect(await violations(page), palette).toEqual([]);
    await expectReachable(page);
    await press(page, "Say where it is", "claude");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("alert")).toBeVisible();
    expect(await violations(page), `${palette}, a refused path`).toEqual([]);
    await expectReachable(page);
    await ws.open("settings", "tools", "reporting");
    await expect(page.locator("code[data-event]")).toHaveCount(6);
    await page.locator("summary").focus();
    await page.keyboard.press("Enter");
    await expect(page.getByLabel("Lines to add")).toBeVisible();
    expect(await violations(page), `${palette}, trust`).toEqual([]);
    await expectReachable(page);
    // Nothing is wider than the window, also not a long command.
    expect(
      await page
        .locator("main")
        .evaluate((main) => main.scrollWidth - main.clientWidth),
    ).toBeLessThanOrEqual(0);
  }
});
