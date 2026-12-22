// Pull requests with the real engine, from the switch to what is drawn. It asks a
// stand-in that contacts nobody, and macOS keeps it from every other one: see
// only-stand-in.sh, which starts no engine if that is not so.

import { chmod, readFile, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { drawerOf, onBranch, toggle } from "./drawer.ts";
import { PROGRAMS, TEST_ENGINE } from "./goober.ts";
import { NOTICE, pane, prButton, prTab } from "./pull-requests.ts";
import {
  expect,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** What the engine's own tests have for it. */
const fixture = (name: string): string =>
  join(
    import.meta.dirname,
    `../../crates/goober-engine/tests/fixtures/gh/${name}`,
  );

/** What the stand-in says, and what it was started with. */
class StandIn {
  readonly #folder: string;
  constructor(ws: Workspace) {
    this.#folder = join(ws.goober.dir, "home/say");
  }
  /** In one step, because it can be read at any time. */
  async says(name: string, text: string): Promise<void> {
    const place = join(this.#folder, name);
    await writeFile(`${place}.next`, text);
    await rename(`${place}.next`, place);
  }
  async starts(): Promise<string[]> {
    const text = await readFile(join(this.#folder, "starts"), "utf8").catch(
      () => "",
    );
    return text.split("\n").filter(Boolean);
  }
}

/**
 * The same workspace with an engine that finds only the stand-in, which has one open
 * pull request for the branch in `folder`. Never start another engine for it.
 */
async function onlyStandIn(ws: Workspace, folder: string): Promise<StandIn> {
  await git(
    folder,
    "remote",
    "add",
    "origin",
    "https://github.com/acme/shop.git",
  );
  await ws.goober.close();
  await ws.goober.stopEngine();
  await writeFile(join(ws.goober.dir, "home/.zprofile"), PROGRAMS);
  const engine = join(ws.goober.dir, "engine-with-stand-in");
  const all = [join(import.meta.dirname, "only-stand-in.sh"), TEST_ENGINE];
  const words = [...all, fixture("stand-in.sh")].map((it) => `'${it}'`);
  await writeFile(engine, `#!/bin/sh\nexec /bin/sh ${words.join(" ")} "$@"\n`);
  await chmod(engine, 0o755);
  await ws.launch(engine);

  const standIn = new StandIn(ws);
  const list = JSON.parse(await readFile(fixture("list-open.json"), "utf8"));
  list[0].headRefOid = await git(folder, "rev-parse", "HEAD");
  await standIn.says("time", "0\n");
  await standIn.says("list.json", JSON.stringify(list));
  for (const name of ["checks-passed", "checks-mixed", "required"])
    await standIn.says(
      `${name.replace("-passed", "")}.json`,
      await readFile(fixture(`${name}.json`), "utf8"),
    );
  return standIn;
}

test("while it is off no program is started for it, whatever the user looks at", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const standIn = await onlyStandIn(ws, made);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await prTab(page).click();
  const notice = drawerOf(page).locator(".drawer-nothing");
  await expect
    .soft(notice)
    .toContainText(
      NOTICE.replace(
        "goober/gift-cards",
        await git(made, "branch", "--show-current"),
      ),
    );
  // Everything that makes it ask again where it is on.
  await ws.goober.app.evaluate(({ powerMonitor }) => {
    powerMonitor.emit("suspend");
    powerMonitor.emit("resume");
  });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await ws.open("projects", "project", desk.project, "settings");
  const setting = page.getByRole("checkbox", { name: /pull requests/ });
  await expect.soft(setting).not.toBeChecked();
  await desk.show();
  await expect.soft(prButton(page)).toHaveCount(0);
  // The engine has answered all of it by now. Where it is on it starts one as soon as
  // somebody looks.
  const { workspace } = await ws.call("project.get", { id: desk.project });
  const status = await ws.call("pr.status", { folder_id: workspace.id });
  expect.soft(status.state).toBe("off");
  expect(await standIn.starts()).toEqual([]);
});

test("a click turns it on, and what the engine finds out is drawn", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const standIn = await onlyStandIn(ws, made);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await prTab(page).click();
  await page.getByRole("button", { name: "Turn on for this project" }).click();
  await expect(prButton(page)).toContainText("Passed");
  await expect(pane(page)).toContainText("All 3 checks passed");
  await expect(pane(page)).toContainText("Sell more tea");
  await expect(pane(page)).toHaveAttribute("data-sure", "true");
  expect((await standIn.starts()).join("\n")).toContain("pr list");
  expect(await violations(page)).toEqual([]);

  // The folder goes on with a commit that GitHub has not seen.
  await writeFile(join(made, "page.txt"), "two\n");
  await git(made, "commit", "-aqm", "Second");
  await expect(prButton(page)).toContainText("Passed, earlier commit");
  await expect(pane(page)).toContainText("not on GitHub yet");
  await expect(pane(page)).not.toHaveAttribute("data-sure");

  // Turned off in the settings, all of it is gone.
  await ws.open("projects", "project", desk.project, "settings");
  const setting = page.getByRole("checkbox", { name: /pull requests/ });
  await expect(setting).toBeChecked();
  await setting.click();
  await expect(setting).not.toBeChecked();
  await desk.show();
  await expect(prButton(page)).toHaveCount(0);
  await expect(drawerOf(page)).toContainText("Turn on for this project");
});

test("a check fails while somebody types in a terminal, who just goes on", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const standIn = await onlyStandIn(ws, made);
  const passed = JSON.parse(
    await readFile(fixture("checks-passed.json"), "utf8"),
  );
  const first = (as: object) =>
    standIn.says(
      "checks.json",
      JSON.stringify([{ ...passed[0], ...as }, ...passed.slice(1)]),
    );
  await first({
    bucket: "pending",
    state: "IN_PROGRESS",
    completedAt: "0001-01-01T00:00:00Z",
  });
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await prTab(page).click();
  await page.getByRole("button", { name: "Turn on for this project" }).click();
  await expect(prButton(page)).toContainText("2 of 3 done");
  // The button closes the drawer, and says how it goes on.
  await prButton(page).click();
  await expect(drawerOf(page)).toHaveCount(0);
  await desk.terminalBy("Meta+t");
  await page.keyboard.type("echo one ");
  await first({ bucket: "fail", state: "FAILURE" });
  // By itself it asks about once a minute. The answer comes in the same way.
  const { workspace } = await ws.call("project.get", { id: desk.project });
  await ws.call("pr.refresh", { folder_id: workspace.id });
  await expect(prButton(page)).toContainText("1 failed");
  await page.keyboard.type("two\n");
  await desk.reads(/^one two$/m);
  await expect(drawerOf(page)).toHaveCount(0);
});

test("another branch in the folder is named, and it is the one that is looked for", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const standIn = await onlyStandIn(ws, made);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.show();
  await toggle(desk);
  await prTab(page).click();
  await page.getByRole("button", { name: "Turn on for this project" }).click();
  await expect(prButton(page)).toContainText("Passed");
  await expect(drawerOf(page)).not.toContainText("The folder is on");

  await standIn.says("list.json", "[]");
  await git(made, "switch", "-qc", "other");
  const other = drawerOf(page).getByText("The folder is on other now.");
  await expect(other).toBeVisible();
  // GitHub is asked only so often, so this can take a minute.
  await expect(drawerOf(page)).toContainText("No pull request yet", {
    timeout: 90_000,
  });
  await expect(other).toBeVisible();
  expect((await standIn.starts()).at(-1)).toContain("--head other ");
  expect(await violations(page)).toEqual([]);

  await git(made, "switch", "-q", "-");
  await expect(other).toHaveCount(0);
});
