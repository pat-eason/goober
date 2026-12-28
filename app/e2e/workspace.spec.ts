import { mkdir, readdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { COLORS, ICONS, type WorkspaceState } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { StubEngine } from "../src/main/engine/testing/stub-engine.ts";
import { Installed } from "./stand-ins.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const heading = (page: Page) => page.locator("main h1");
const tree = (page: Page) => page.locator('[data-tour-part="nav-tree"]');
const idIn = (page: Page) =>
  page.evaluate(() => location.hash.split("/").at(-1) as string);
/** Of the project whose page or new session it is. */
const projectIn = (page: Page) =>
  page.evaluate(() => location.hash.split("/")[3] as string);

test("settings_flow: an agent, a channel, a project in a folder and a session", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { page } = ws;
  const folder = await ws.folder("shop");

  await page.getByRole("link", { name: "Agents" }).click();
  await page.getByRole("link", { name: "New agent" }).click();
  await expect(page.getByLabel("Name", { exact: true })).toBeFocused();
  await page.keyboard.type("Finch");
  await page.getByRole("radio", { name: /^Another model/ }).check();
  await page.getByLabel("Where its model comes from").selectOption("fireworks");
  await page.getByLabel("The model's id").fill("accounts/fireworks/models/any");
  await page.getByLabel("Personality").fill("Looks for what we will regret.");
  await page.getByRole("button", { name: /^Add .*Finch/ }).click();
  await expect(heading(page)).toHaveText("Finch");
  const finch = await idIn(page);
  expect(await ws.call("agent.get", { id: finch })).toMatchObject({
    agent: {
      handle: { text: "finch" },
      provider: "fireworks",
      model: "accounts/fireworks/models/any",
    },
    persona: { text: "Looks for what we will regret." },
  });

  await tree(page).getByRole("link", { name: "New channel" }).click();
  await expect(heading(page)).toHaveText("New channel");
  await page.getByLabel("Name", { exact: true }).fill("Growth");
  await page.getByLabel("What it's for").fill("Paid orders.");
  await expect(page.getByRole("checkbox", { name: /Margo/ })).toBeChecked();
  await expect(page.getByRole("checkbox", { name: /Finch/ })).toBeChecked();
  await page.getByRole("button", { name: "Add channel" }).click();
  await expect(heading(page)).toHaveText("Growth");
  const channel = await idIn(page);
  expect(await ws.call("channel.get", { id: channel })).toMatchObject({
    name: { text: "Growth" },
    purpose: { text: "Paid orders." },
    agents: [margo, finch],
    lead: margo,
  });

  await ws.folderDialog(folder);
  await tree(page).getByRole("link", { name: "New project" }).click();
  await expect(heading(page)).toHaveText("New project");
  await page.getByRole("radio", { name: "A folder" }).check();
  await page.getByLabel("Project name").fill("checkout");
  await page.getByRole("button", { name: "Choose folder" }).click();
  await expect(page.locator(".path")).toHaveText(folder);
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await page.getByRole("button", { name: "Create project" }).click();
  // The first session can begin right away.
  await expect(heading(page)).toHaveText("New session");
  await expect(page.locator("main textarea")).toBeFocused();
  const project = await projectIn(page);
  expect(await ws.call("project.get", { id: project })).toMatchObject({
    channel_id: channel,
    workspace: {
      kind: "folder",
      path: { text: `/private${folder}` },
    },
  });

  // Until here nobody was asked anything. The first message is the first cost.
  expect(await ws.requests()).toEqual([]);
  expect((await ws.call("session.list", {})).items).toEqual([]);
  await page.locator("main textarea").fill("Where do we start?");
  await page.keyboard.press("Enter");
  const session = await ws.begun();
  await expect(
    tree(page).getByRole("link", { name: "Where do we start?" }),
  ).toHaveAttribute("aria-current", "page");
  expect(await ws.call("session.get", { id: session })).toMatchObject({
    project_id: project,
    agents: [margo, finch],
    lead: margo,
  });
  await ws.quiet(session);
  expect(await ws.requests()).toHaveLength(1);
});

test("folder_dialog: the main process asks, and the page gets the chosen path", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.call("channel.create", { name: "Growth" });
  const { page } = ws;
  const folder = await ws.folder("shop");
  const asked = await ws.folderDialog(folder);
  // Nobody has clicked anything, so there is no dialog.
  expect(await page.evaluate(() => window.goober.chooseFolder())).toBeNull();
  expect(await asked()).toEqual([]);

  await ws.open("projects", "new-project");
  await page.getByRole("radio", { name: "A folder" }).check();
  await page.getByLabel("Project name").fill("checkout");
  await page.getByRole("button", { name: "Create project" }).click();
  await expect(page.getByRole("alert")).toContainText("Choose a folder first");
  const choose = page.getByRole("button", { name: "Choose folder" });
  await expect(choose).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator(".path")).toHaveText(folder);
  // On top of our window, for folders only, and one of them.
  expect(await asked()).toEqual([
    expect.objectContaining({
      ours: true,
      properties: ["openDirectory", "createDirectory"],
    }),
  ]);

  // Closing the dialog leaves what was chosen before.
  const again = page.getByRole("button", { name: "Choose another" });
  const closed = await ws.folderDialog(null);
  await again.click();
  await expect.poll(async () => (await closed()).length).toBe(1);
  await expect(page.locator(".path")).toHaveText(folder);

  // The engine decides. What it says is next to the button.
  for (const [path, why] of [
    [ws.goober.dir, "can't use your whole home folder"],
    ["/", "can't use your whole home folder"],
    [join(folder, "gone"), "There is no folder there"],
  ] as const) {
    await ws.folderDialog(path);
    await again.click();
    await expect(page.locator(".path")).toHaveText(path);
    await page.getByRole("button", { name: "Create project" }).click();
    await expect(page.getByRole("alert")).toContainText(why);
    await expect(again).toBeFocused();
  }
  expect(await ws.goober.call("project.list")).toMatchObject({
    result: { items: [] },
  });

  // A path is shown with everything that is in it.
  const odd = await ws.folder("a‮b");
  await ws.folderDialog(odd);
  await again.click();
  await expect(page.locator(".path")).toContainText("a<U+202E>b");
  // There is nothing else in the page that reads the disk.
  const names = await page.evaluate(() => Object.keys(window.goober).sort());
  expect(names).toEqual([
    "chatgptSignIn",
    "chooseFolder",
    "invoke",
    "keepLook",
    "lastLook",
    "onMenu",
    "onNotified",
    "onSleep",
    "onStatus",
    "subscribe",
    "terminalPort",
  ]);
});

test("duplicate_handle: it says who has it, and nothing is made", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { page } = ws;
  await ws.open("agents", "new");
  await page.getByLabel("Name", { exact: true }).fill("Another");
  await page.getByRole("radio", { name: /^Another model/ }).check();
  const model = page.getByLabel("The model's id");
  await model.fill("claude-opus-5-5");
  const handle = page.getByLabel("Handle");
  const problem = page.getByRole("alert");
  const add = page.getByRole("button", { name: /^Add .*Another/ });
  await handle.fill("margo");
  await add.click();
  await expect(problem).toHaveText("⁨Margo⁩ already uses @margo. Pick another.");
  await expect(handle).toBeFocused();
  await expect(handle).toHaveAttribute("aria-invalid", "true");
  // Everything else that was typed is still there.
  await expect(model).toHaveValue("claude-opus-5-5");
  await handle.fill("goober");
  await add.click();
  await expect(problem).toContainText("Goober speaks under this handle");
  await handle.fill("Not A Handle");
  await add.click();
  await expect(problem).toContainText("Start with a letter");
  await ws.call("agent.archive", { id: margo });
  await handle.fill("margo");
  await add.click();
  await expect(problem).toContainText("is archived and keeps @margo");
  const list = (await ws.goober.call("agent.list")) as {
    result: { items: { id: string }[] };
  };
  expect(list.result.items.map(({ id }) => id)).toEqual([margo]);

  // The same for one that exists.
  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await ws.open("agents", agent.id);
  await handle.fill("margo");
  await handle.press("Enter");
  await expect(problem).toContainText("Not saved.");
  await expect(problem).toContainText("keeps @margo");
  await expect(handle).toHaveValue("margo");
  await handle.press("Escape");
  await expect(handle).toHaveValue("finch");
  expect((await ws.call("agent.get", { id: agent.id })).agent.handle).toEqual({
    text: "finch",
  });
});

/** Where a name is drawn, and what is drawn right before it. */
const marksBeside = (page: Page, name: string) =>
  page.evaluate((name) => {
    const found: string[] = [];
    for (const each of document.querySelectorAll(".name")) {
      if (each.textContent !== name || !each.checkVisibility()) continue;
      // In the top bar and at the top of its page it has the mark elsewhere.
      if (each.closest(".trail, h1")) continue;
      const mark = each.parentElement?.querySelector<HTMLElement>(".mark");
      found.push(`${mark?.dataset.color} ${mark?.dataset.icon}`);
    }
    return found;
  }, name);

test("identifiers_ui: the next colour and icon, and another one everywhere at once", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  // Two channels and two projects, each made without being asked for a look.
  const made: { channel: string[]; project: string[] } = {
    channel: [],
    project: [],
  };
  for (const name of ["First", "Second"]) {
    await ws.open("projects", "new-channel");
    await page.getByLabel("Name", { exact: true }).fill(name);
    await page.getByRole("button", { name: "Add channel" }).click();
    await expect(heading(page)).toHaveText(name);
    made.channel.push(await idIn(page));
    await ws.folderDialog(await ws.folder(`of-${name}`));
    await page
      .getByRole("main")
      .getByRole("link", { name: "New project" })
      .click();
    await expect(heading(page)).toHaveText("New project");
    await page.getByRole("radio", { name: "A folder" }).check();
    await page.getByLabel("Project name").fill(`project-${name}`);
    await page.getByRole("button", { name: "Choose folder" }).click();
    await expect(page.locator(".path")).toBeVisible();
    await page.getByRole("button", { name: "Create project" }).click();
    await expect(heading(page)).toHaveText("New session");
    made.project.push(await projectIn(page));
  }
  for (const [at, name] of ["First", "Second"].entries()) {
    const look = `${COLORS[at]} ${ICONS[at]}`;
    expect(new Set(await marksBeside(page, name))).toEqual(new Set([look]));
    expect(new Set(await marksBeside(page, `project-${name}`))).toEqual(
      new Set([look]),
    );
  }
  // A channel is a filled tile. A project is its icon alone.
  const background = (selector: string) =>
    page
      .locator(`.tree ${selector}`)
      .first()
      .evaluate((mark) => getComputedStyle(mark).backgroundColor);
  expect(await background(".channel-mark")).toBe("rgb(240, 179, 196)");
  expect(await background(".project-mark")).toBe("rgba(0, 0, 0, 0)");

  for (const [kind, name] of [
    ["channel", "First"],
    ["project", "project-First"],
  ] as const) {
    const id = made[kind][0] as string;
    await ws.open(
      "projects",
      kind,
      id,
      ...(kind === "project" ? ["settings"] : []),
    );
    await page.getByRole("radio", { name: "Sage" }).click();
    await page.getByRole("radio", { name: "Compass" }).click();
    // In the tree and in the preview, and as the mark of the page.
    const beside = await marksBeside(page, name);
    expect(beside.length).toBeGreaterThanOrEqual(2);
    expect(new Set(beside)).toEqual(new Set(["sage compass"]));
    const top = page.locator(".page-header .mark");
    await expect(top).toHaveAttribute("data-color", "sage");
    await expect(top).toHaveAttribute("data-icon", "compass");
    await expect(page.getByText("Color Sage")).toBeVisible();
    await expect(page.getByText("Icon Compass")).toBeVisible();
    await expect
      .poll(() => ws.call(`${kind}.get`, { id }))
      .toMatchObject({ color: "sage", icon: "compass" });
    // The arrows choose too, and the one after sage is sand.
    await page.getByRole("radio", { name: "Sage" }).focus();
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("radio", { name: "Sand" })).toBeChecked();
    await expect
      .poll(() => ws.call(`${kind}.get`, { id }))
      .toMatchObject({ color: "sand", icon: "compass" });
  }
  // A quick change of mind ends with the last choice, here and in the engine.
  await page.evaluate(() => {
    for (const each of document.querySelectorAll<HTMLElement>(".colors input"))
      each.click();
  });
  await expect(page.getByRole("radio", { name: "Grey" })).toBeChecked();
  await expect
    .poll(() => ws.call("project.get", { id: made.project[0] as string }))
    .toMatchObject({ color: "grey" });
  await expect(page.getByRole("radio", { name: "Grey" })).toBeChecked();
});

test("channel_project_settings: what is changed stays, and archiving only hides", async ({
  ws,
}) => {
  await new Installed(ws).install("codex");
  const { margo } = await ws.onboard();
  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  const finch = agent.id;
  const { channel, project } = await ws.project([margo]);
  const { id: other } = await ws.call("channel.create", { name: "Platform" });
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  await writeFile(join(ws.folders, "shop", "kept.txt"), "kept");
  let { page } = ws;

  await ws.open("projects", "project", project, "settings");
  const name = page.getByLabel("Name", { exact: true });
  const purpose = page.getByLabel("What it's for");
  await name.fill("checkout-redesign");
  await name.press("Enter");
  await expect(heading(page)).toHaveText("checkout-redesign");
  await expect(tree(page)).toContainText("checkout-redesign");
  await purpose.fill("Fewer steps.\nNo surprises.");
  await page.getByRole("radio", { name: "Lilac" }).click();
  await page.getByLabel("Coding tool for new builds").selectOption("codex");
  await page.getByLabel("Channel", { exact: true }).selectOption(other);
  await expect(page.getByText("There is nobody in")).toBeVisible();

  await ws.open("projects", "channel", channel);
  await name.fill("Growing");
  await name.press("Enter");
  await purpose.fill("Paid orders.");
  await page.getByRole("radio", { name: "Rocket" }).click();
  await page.getByRole("checkbox", { name: "Finch" }).click();
  await page.getByRole("radio", { name: "Finch answers by default" }).click();
  await page.getByRole("checkbox", { name: "Margo" }).click();

  const expected = async () => {
    expect(await ws.call("project.get", { id: project })).toMatchObject({
      channel_id: other,
      name: { text: "checkout-redesign" },
      purpose: { text: "Fewer steps.\nNo surprises." },
      color: "lilac",
      coding_tool: "codex",
    });
    expect(await ws.call("channel.get", { id: channel })).toMatchObject({
      name: { text: "Growing" },
      purpose: { text: "Paid orders." },
      icon: "rocket",
      agents: [finch],
      lead: finch,
    });
  };
  await expect(async () => expected()).toPass();
  await ws.restart();
  page = ws.page;
  await expected();
  await ws.open("projects", "project", project, "settings");
  await expect(page.getByLabel("What it's for")).toHaveValue(
    "Fewer steps.\nNo surprises.",
  );
  await expect(page.getByLabel("Coding tool for new builds")).toHaveValue(
    "codex",
  );
  await expect(page.getByLabel("Channel", { exact: true })).toHaveValue(other);

  // Archiving hides the channel and the project in it, and has an Undo.
  await ws.open("projects", "channel", other);
  const archive = page.getByRole("button", { name: "Archive" });
  await archive.click();
  await expect(tree(page)).not.toContainText("Platform");
  await expect(tree(page)).not.toContainText("checkout-redesign");
  await expect(page.locator(".toast")).toContainText("is archived");
  // It stays for as long as the pointer is on it.
  await page.locator(".toast p").hover();
  await expect(page.getByRole("button", { name: "Bring back" })).toBeFocused();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(tree(page)).toContainText("checkout-redesign");
  await expect(page.locator(".toast")).toHaveCount(0);
  await archive.click();
  await expect(page.getByRole("button", { name: "Bring back" })).toBeVisible();
  // The button changes before the engine has answered, and this comes after.
  await expect(page.locator(".toast")).toContainText("is archived");

  await ws.restart();
  page = ws.page;
  expect(await ws.call("channel.get", { id: other })).toMatchObject({
    archived: true,
  });
  await expect(tree(page)).toContainText("Growing");
  await expect(tree(page)).not.toContainText("Platform");
  // Nothing else has changed: the project, its session and its files.
  expect(await ws.call("project.get", { id: project })).toMatchObject({
    state: "open",
    workspace: { state: "ready" },
  });
  expect(await ws.call("session.get", { id: session })).toMatchObject({
    state: "open",
  });
  expect(await readdir(join(ws.folders, "shop"))).toEqual(["kept.txt"]);

  // There is a way back to it.
  await page.getByRole("link", { name: "Projects", exact: true }).click();
  await page.getByRole("main").getByRole("link", { name: "Platform" }).click();
  await page.getByRole("button", { name: "Bring back" }).click();
  await expect(tree(page)).toContainText("Payment step");
});

test("followup_controls: what was put away comes back", async ({ ws }) => {
  const { margo } = await ws.onboard();
  const { project } = await ws.project([margo]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  const { page } = ws;
  // It comes when the engine has done it. The tree shows it before that.
  const toast = page.locator(".toast");

  await ws.open("agents", margo);
  await page.getByRole("button", { name: "Archive" }).click();
  await expect(toast).toContainText("is archived");
  expect((await ws.call("agent.get", { id: margo })).agent.archived).toBe(true);
  await expect(
    page.getByRole("heading", { name: "Archived", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Bring back" }).click();
  await expect(toast).toContainText("is back");
  expect((await ws.call("agent.get", { id: margo })).agent.archived).toBe(
    false,
  );

  await ws.open("projects", "session", session, "settings");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect(tree(page)).not.toContainText("Payment step");
  await expect(toast).toContainText("Payment step⁩ is closed");
  expect((await ws.call("session.get", { id: session })).state).toBe("closed");
  await ws.open("projects", "project", project, "page");
  await page.getByRole("main").getByText("Payment step").click();
  await page.getByRole("link", { name: "Session settings" }).click();
  await page.getByRole("button", { name: "Open again" }).click();
  await expect(tree(page)).toContainText("Payment step");
  await expect(toast).toContainText("is open again");
  expect((await ws.call("session.get", { id: session })).state).toBe("open");

  await ws.open("projects", "project", project, "settings");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect(page.getByLabel("Name", { exact: true })).toBeDisabled();
  await expect(tree(page)).not.toContainText("checkout");
  await expect(toast).toContainText("checkout⁩ is closed");
  // Its folder has to be where it was, and the reason is next to the button.
  const folder = join(ws.folders, "shop");
  await rename(folder, `${folder}-moved`);
  const open = page.getByRole("button", { name: "Open again" });
  await open.click();
  await expect(page.getByRole("alert")).toContainText("There is no folder");
  expect((await ws.call("project.get", { id: project })).state).toBe("closed");
  await rename(`${folder}-moved`, folder);
  await open.click();
  await expect(page.getByLabel("Name", { exact: true })).toBeEnabled();
  await expect(tree(page)).toContainText("checkout");
  expect((await ws.call("project.get", { id: project })).state).toBe("open");
});

test("followup_controls: deleting for good asks first and says what it kept", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { project } = await ws.project([margo]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["A reply"] }]);
  await ws.call("session.send_message", { session_id: session, text: "Hello" });
  await expect
    .poll(
      async () =>
        (await ws.goober.call("message.list", {
          session_id: session,
        })) as object,
    )
    .toMatchObject({
      result: { messages: [{ state: "complete" }, { state: "complete" }] },
    });
  const { page } = ws;
  // Not by its role, which a closed one that is still in the page has no more.
  const dialog = page.locator("dialog");

  // The text about the user.
  await ws.open("settings", "you");
  const erase = page.getByRole("button", { name: "Delete what you wrote" });
  await erase.click();
  await expect(dialog).toContainText("every earlier version");
  await expect(dialog).toContainText("can't be undone");
  await expect(dialog).toContainText("Time Machine");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(erase).toBeFocused();
  expect((await ws.call("profile.get", {})).about).toEqual({
    text: "About Robin.",
  });
  await erase.click();
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(page.getByText("Deleted for good, with every")).toBeVisible();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByLabel("About you")).toHaveValue("");
  await expect(page.locator(".purged")).toContainText("deleted for good");
  expect(await ws.call("profile.get", {})).toMatchObject({
    name: { text: "Robin" },
    about: "purged",
  });

  // The personality of an agent.
  await ws.open("agents", margo);
  await expect(page.getByLabel("Personality")).toHaveValue("Asks what breaks.");
  await page.getByRole("button", { name: "Delete the personality" }).click();
  await expect(dialog).toContainText("The agent stays");
  await dialog.getByRole("button", { name: "Delete it for good" }).click();
  await expect(page.locator(".purged")).toContainText("works without one");
  expect(await ws.call("agent.get", { id: margo })).toMatchObject({
    agent: { name: { text: "Margo" } },
    persona: "purged",
  });

  // What a project is called and where it is.
  await ws.open("projects", "project", project, "settings");
  await expect(page.getByText("Delete its name and folder")).toHaveCount(0);
  // It looks closed at once. If the user is faster than the engine, the message
  // about closing comes while the name is being deleted.
  const engine = (await ws.goober.enginePid()) as number;
  process.kill(engine, "SIGSTOP");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(dialog).toContainText("What goes:");
  await expect(dialog).toContainText("What stays: the folder on your Mac");
  await dialog.getByRole("button", { name: "Delete them for good" }).click();
  process.kill(engine, "SIGCONT");
  await expect(heading(page)).toHaveText("Deleted name");
  // Nothing on the screen repeats it, such as the message about closing it.
  await expect(page.locator(".toast")).toHaveCount(0);
  expect(await page.content()).not.toContain("checkout");
  await expect(heading(page).locator(".purged")).toBeVisible();
  const kept = page.locator(".kept li");
  await expect(kept).toHaveText([
    "2 messages",
    "1 title of a session or thread",
    "0 instructions to coding runs",
  ]);
  expect(await ws.call("project.get", { id: project })).toMatchObject({
    name: "purged",
    workspace: { path: "purged" },
  });
  expect(await readdir(ws.folders)).toEqual(["shop"]);
  // Nothing leads back, and the numbers can be had again.
  await expect(page.getByRole("button", { name: "Open again" })).toHaveCount(0);
  await ws.open("projects", "project", project);
  await expect(page.getByText("Deleted, so nobody knows it")).toBeVisible();
  await ws.open("projects", "project", project, "settings");
  await page.getByRole("button", { name: "Show what was kept" }).click();
  await expect(kept.first()).toHaveText("2 messages");
});

test("names: somebody's text is text, whatever is in it", async ({ ws }) => {
  const { margo } = await ws.onboard();
  const markup = `<img src=x onerror="document.title='run'"><b>bold</b>`;
  const rtl = "שלום עולם 123";
  const long = "long".repeat(25);
  const { channel, project } = await ws.project([margo], {
    channel: markup,
    project: rtl,
  });
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: long,
  });
  await ws.call("agent.update", { id: margo, name: long });
  const { page } = ws;

  await ws.open("projects", "channel", channel);
  await expect(heading(page)).toHaveText(markup);
  await expect(tree(page)).toContainText(markup);
  expect(await page.locator(".name *").count()).toBe(0);
  expect(await page.evaluate(() => document.title)).toBe("Goober");

  // It runs the other way, inside its own place and nowhere else.
  await ws.open("projects", "project", project, "page");
  const name = heading(page).locator(".name");
  expect(await name.evaluate((name) => name.tagName)).toBe("BDI");
  expect(await name.evaluate((name) => getComputedStyle(name).direction)).toBe(
    "rtl",
  );
  const mark = await page.locator(".tree .project-mark").boundingBox();
  const text = await page.locator(".tree .tree-project .name").boundingBox();
  expect(mark && text && mark.x < text.x).toBe(true);

  // One endless word: cut in the tree, whole on its page and in the tooltip.
  await ws.open("projects", "session", session);
  const inTree = page.locator(".tree .tree-session .name");
  await expect(inTree).toHaveAttribute("title", long);
  await expect(inTree).toHaveText(long);
  for (const [width, height] of [
    [1440, 900],
    [480, 600],
  ] as const) {
    await page.setViewportSize({ width, height });
    for (const address of [
      ["projects"],
      ["projects", "session", session],
      ["projects", "project", project, "page"],
      ["projects", "project", project, "new"],
      ["projects", "channel", channel],
      ["agents", margo],
      ["settings", "keys"],
    ]) {
      await ws.open(...address);
      await expectNoSideways(page, `${width} ${address.join("/")}`);
    }
  }
});

/** Nothing sticks out at the side of the window, or of the screen in it. */
async function expectNoSideways(page: Page, where: string): Promise<void> {
  const wide = await page.evaluate(() =>
    [
      document.documentElement,
      ...document.querySelectorAll(".screen, .sidebar-inside"),
    ]
      .filter((each) => each.scrollWidth > each.clientWidth)
      .map((each) => `${each.className} ${each.scrollWidth}`),
  );
  expect(wide, where).toEqual([]);
}

/** Every page there is, with something in it. */
async function everyScreen(ws: Workspace): Promise<string[][]> {
  const { margo } = await ws.onboard();
  const { channel, project } = await ws.project([margo]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  const { id: closed } = await ws.call("session.create", {
    project_id: project,
  });
  await ws.call("session.close", { id: closed });
  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "fireworks",
    model: "accounts/fireworks/models/unlisted",
  });
  await ws.call("project.set_agents", { id: project, agents: [agent.id] });
  // A channel that is only archived, and one whose name is gone as well.
  const ended: string[] = [];
  for (const name of ["Platform", "Campaigns"]) {
    const { id } = await ws.call("channel.create", { name });
    await ws.call("channel.archive", { id });
    ended.push(id);
  }
  const [archived = "", purged = ""] = ended;
  await ws.call("channel.purge", { id: purged });
  return [
    ["projects"],
    ["projects", "channel", channel],
    ["projects", "channel", archived],
    ["projects", "channel", purged],
    ["projects", "project", project, "page"],
    ["projects", "project", project, "new"],
    ["projects", "project", project, "settings"],
    ["projects", "session", session],
    ["projects", "session", session, "settings"],
    ["projects", "session", closed],
    ["projects", "new-channel"],
    ["projects", "new-project"],
    ["projects", "new-session"],
    ["projects", "project", "gone"],
    ["agents"],
    ["agents", "new"],
    ["agents", "new", "projects", "session", session],
    ["agents", margo, "model"],
  ];
}

test("a11y: every screen, empty and not, and everything by keyboard", async ({
  ws,
}) => {
  const { page } = ws;
  for (const address of [
    ["projects"],
    ["agents"],
    ["projects", "new-project"],
  ]) {
    await ws.open(...address);
    expect(await violations(page), `empty ${address}`).toEqual([]);
    await expectReachable(page);
  }
  for (const address of await everyScreen(ws)) {
    await ws.open(...address);
    // In a session it is where the user writes, or what can be read. A form
    // begins in its first field, or with the first thing to do.
    const isTalk =
      (address[1] === "session" && address.length === 3) ||
      (address[1] === "project" && address[3] === "new") ||
      address[1] === "new-session";
    const isForm =
      address.includes("new") ||
      address.includes("model") ||
      address[1]?.startsWith("new-");
    const place = isTalk
      ? "textarea, .log:focus"
      : isForm
        ? "form :focus, .making :focus, .nothing :focus"
        : "main h1";
    await expect(page.locator(place)).toBeFocused();
    expect(await violations(page), address.join("/")).toEqual([]);
    await expectReachable(page);
  }
  // With a message, whose Undo can be reached as well.
  await ws.open("agents");
  await page.getByRole("button", { name: "Archive" }).click();
  await expect(page.locator(".toast")).toBeVisible();
  await page.locator(".toast p").hover();
  await expect(
    page.getByRole("status").getByText("You can undo this"),
  ).toHaveCount(1);
  expect(await violations(page), "a message").toEqual([]);
  await expectReachable(page);
  await page.getByRole("button", { name: "Undo" }).focus();
  await page.keyboard.press("Enter");
  await expect(page.locator(".toast")).toHaveCount(0);
  await expect(page.getByRole("main")).toBeFocused();
});

test("narrow: a small window and large text leave nothing out", async ({
  ws,
}) => {
  const { page } = ws;
  const screens = await everyScreen(ws);
  for (const section of ["you", "notifications", "keys", "limits", "tools"])
    screens.push(["settings", section]);
  screens.push(["settings", "keys", "litellm"]);
  const sizes = [
    { width: 860, height: 600, scale: 1 },
    { width: 480, height: 400, scale: 1 },
    { width: 1440, height: 900, scale: 2 },
    { width: 720, height: 450, scale: 2 },
  ];
  for (const { width, height, scale } of sizes) {
    await page.setViewportSize({ width, height });
    await page.evaluate((scale) => {
      const { style } = document.documentElement;
      style.setProperty("--text-scale", String(scale));
    }, scale);
    for (const address of screens) {
      await ws.open(...address);
      await expectNoSideways(page, `${width} x${scale} ${address.join("/")}`);
      // The top bar keeps its buttons inside the window.
      const buttons = page.locator(".actions .button:visible");
      for (const button of await buttons.all()) {
        const box = await button.boundingBox();
        expect(box && box.x + box.width <= width).toBe(true);
      }
    }
  }
  // Without a sidebar the sections and the projects are in the screen itself.
  await ws.open("settings", "you");
  await page
    .getByRole("main")
    .getByRole("link", { name: "Models and keys" })
    .click();
  await expect(heading(page)).toHaveText("Models and keys");
  await page.getByRole("link", { name: "Projects" }).click();
  await page.getByRole("main").getByRole("link", { name: "checkout" }).click();
  // To where the work in it goes on.
  await expect(heading(page)).toHaveText("Payment step");
});

test("mirror: what another client does shows up, also after the engine was gone", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { channel, project } = await ws.project([margo]);
  const { page } = ws;
  await expect(tree(page)).toContainText("checkout");
  await ws.call("channel.update", { id: channel, name: "Renamed" });
  await expect(tree(page)).toContainText("Renamed");
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "From elsewhere",
  });
  await expect(tree(page)).toContainText("From elsewhere");

  // Without an engine everything is still there, and a change says why not.
  await ws.open("projects", "channel", channel);
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  await page.getByRole("radio", { name: "Sand" }).click();
  await expect(page.locator(".page-header .mark")).toHaveAttribute(
    "data-color",
    "sand",
  );
  process.kill(pid, "SIGKILL");
  // Nobody knows whether it was changed, so it does not say that it was not.
  await expect(page.getByRole("alert")).toHaveText(/^The connection was lost/);
  await expect(page.locator(".page-header .mark")).toHaveAttribute(
    "data-color",
    "rose",
  );
  await expect(tree(page)).toContainText("From elsewhere");
  await ws.goober.connected();
  await ws.call("session.rename", { id: session, title: "After the crash" });
  await expect(tree(page)).toContainText("After the crash");
  await page.getByRole("radio", { name: "Sand" }).click();
  await expect
    .poll(() => ws.call("channel.get", { id: channel }))
    .toMatchObject({ color: "sand" });
});

/** An engine with one channel and one project, that answers when it is told. */
class SmallEngine {
  seq = 7;
  name = "Before";
  closed = false;
  archived = false;
  workspace: WorkspaceState = "ready";
  /** Methods whose requests get no answer until `release`. */
  readonly held = new Set<string>();
  readonly #waiting: (() => void)[] = [];
  stub!: StubEngine;

  static async start(dir: string): Promise<SmallEngine> {
    const engine = new SmallEngine();
    engine.stub = await StubEngine.start(dir, {
      request(client, { id, method }) {
        const answer = () => {
          const found = engine.#answer(method);
          if (found === undefined) client.fail(id, "unknown_method");
          else client.answer(id, found);
        };
        if (engine.held.has(method)) engine.#waiting.push(answer);
        else answer();
      },
    });
    return engine;
  }

  release(): void {
    this.held.clear();
    for (const answer of this.#waiting.splice(0)) answer();
  }

  /** How often the app has asked for this. */
  asked(method: string): number {
    const all = this.stub.clients.flatMap(({ requests }) => requests);
    return all.filter((request) => request.method === method).length;
  }

  #answer(method: string): object | undefined {
    const { seq } = this;
    const page = (items: object[]) => ({ seq, items, next: null });
    const look = { purpose: null, color: "rose", icon: "cart" };
    const channel = {
      ...look,
      id: "c",
      name: { text: this.name },
      agents: [],
      lead: null,
      archived: this.archived,
    };
    const project = {
      ...look,
      id: "p",
      channel_id: "c",
      name: { text: "checkout" },
      coding_tool: null,
      state: this.closed ? "closed" : "open",
      agents: [],
      workspace: {
        id: "w",
        kind: this.workspace === "ready" ? "folder" : "worktree",
        state: this.workspace,
        path: { text: "/shop" },
        branch: null,
        repository_id: null,
      },
    };
    switch (method) {
      case "profile.get":
        return { seq, value: { name: null, call_me: null, about: null } };
      case "settings.get":
        return { seq, value: {} };
      case "limits.get":
      case "limits.get_plan":
        return { burst_ask: "off", daily_stop: "off" };
      case "agent.list":
      case "session.list":
        return page([]);
      case "channel.list":
        return page([channel]);
      case "project.list":
        return page([project]);
      case "project.get":
        return { seq, value: project };
      case "workspace.check":
        return { missing: [], returned: [], unknown: [] };
      case "project.close":
        this.closed = true;
        return { seq, value: { ...project, state: "closed" } };
      case "project.purge": {
        const kept = { titles: 0, messages: 0, briefs: 0 };
        return { seq, value: { finished: true, blocked_by: null, kept } };
      }
      case "channel.archive":
        this.archived = true;
        return { seq, value: { ...channel, archived: true } };
      case "channel.purge": {
        const said = { titles: 0, messages: 0, briefs: 0 };
        const kept = { projects: 1, said };
        return { seq, value: { finished: true, blocked_by: null, kept } };
      }
      case "events.subscribe":
        return { seq };
      default:
        return undefined;
    }
  }
}

test("deleting waits until what was changed before is done", async ({
  goober,
}) => {
  const engine = await SmallEngine.start(goober.dir);
  const page = await goober.launch();
  await expect(tree(page)).toContainText("checkout");
  await page.evaluate(() => {
    location.hash = "#/projects/project/p/settings";
  });
  engine.held.add("project.close");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  const button = page.getByRole("button", { name: "Delete them for good" });
  await button.click();
  await expect(button).toHaveAttribute("aria-disabled", "true");
  await expect.poll(() => engine.asked("project.close")).toBe(1);
  // Something that was asked for later has its answer, so this is no accident.
  await page.evaluate(() => window.goober.invoke("limits.get"));
  expect(engine.asked("project.purge")).toBe(0);
  engine.release();
  await expect(page.getByText("Goober kept what was said")).toBeVisible();
  expect(engine.asked("project.purge")).toBe(1);
  // What was said about closing it is gone too.
  await expect(page.getByText("is closed.")).toHaveCount(0);

  // The same for the channel, which looks archived at once.
  await page.evaluate(() => {
    location.hash = "#/projects/channel/c";
  });
  engine.held.add("channel.archive");
  await page.getByRole("button", { name: "Archive" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Delete it for good" }).click();
  await expect.poll(() => engine.asked("channel.archive")).toBe(1);
  await page.evaluate(() => window.goober.invoke("limits.get"));
  expect(engine.asked("channel.purge")).toBe(0);
  engine.release();
  await expect(page.getByText("Goober kept what is in")).toBeVisible();
  expect(engine.asked("channel.purge")).toBe(1);
  await expect(page.getByText("is archived.")).toHaveCount(0);
  await goober.close();
  await engine.stub.stop();
});

test("worktree: each state is one line, and follows the engine", async ({
  goober,
}) => {
  const engine = await SmallEngine.start(goober.dir);
  engine.workspace = "creating";
  const page = await goober.launch();
  await expect(tree(page)).toContainText("checkout");
  const line = page.locator("[data-workspace]");
  const said: Partial<Record<WorkspaceState, string>> = {
    creating: "still making",
    setup_running: "is running",
    setup_failed: "didn't finish",
    removing: "to the Trash",
    trashed: "is in the Trash",
    forgotten: "doesn't know",
  };
  for (const at of ["page", "settings"]) {
    // The page of the project has a heading for it, and other pages a line.
    if (at === "page") said.missing = "folder is gone";
    else said.missing = "isn't where it was";
    await page.evaluate((at) => {
      location.hash = `#/projects/project/p/${at}`;
    }, at);
    for (const [state, words] of Object.entries(said)) {
      engine.workspace = state as WorkspaceState;
      engine.seq++;
      // As the engine does it: the event doesn't say whose workspace it is.
      await expect.poll(() => engine.stub.followers().length).toBe(1);
      engine.stub.followers()[0]?.push({
        push: "event",
        seq: engine.seq,
        ts: 0,
        actor: "system",
        kind: "workspace.changed",
        entity_type: "workspace",
        entity_id: "w",
        data: {},
      });
      await expect(line).toHaveAttribute("data-workspace", state);
      await expect(line).toContainText(words);
      await expect(line).toContainText("Sessions still work.");
    }
  }
  await goober.close();
  await engine.stub.stop();
});

test("mirror: a page that fell behind gets everything again", async ({
  goober,
}) => {
  const engine = await SmallEngine.start(goober.dir);
  const { stub } = engine;
  await goober.launch();
  await expect(tree(goober.page)).toContainText("Before");
  const since = () =>
    stub
      .followers()
      .flatMap(({ requests }) => requests.map(({ params }) => params));
  await expect.poll(since).toEqual([{ since_seq: 7 }]);

  // The numbers go back, as they do when a power cut has undone something.
  engine.name = "After";
  engine.seq = 3;
  stub.followers()[0]?.push({ push: "resync_required" });
  await expect(tree(goober.page)).toContainText("After");
  await expect.poll(since).toEqual([{ since_seq: 7 }, { since_seq: 3 }]);
  await goober.close();
  await stub.stop();
});

test("drafts: typing is not disturbed by what changes meanwhile", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { channel } = await ws.project([margo]);
  const { page } = ws;
  await ws.open("projects", "channel", channel);
  const name = page.getByLabel("Name", { exact: true });
  await name.fill("Being typed");
  await ws.call("channel.update", { id: channel, name: "From elsewhere" });
  await expect(heading(page)).toHaveText("From elsewhere");
  await expect(name).toHaveValue("Being typed");
  // A name that the engine refuses stays in its field, and nowhere else.
  await name.fill("bad‮name");
  await name.press("Enter");
  await expect(page.getByRole("alert")).toContainText("Not saved");
  await expect(heading(page)).toHaveText("From elsewhere");
  await expect(name).toHaveValue("bad‮name");
  await name.press("Escape");
  await expect(name).toHaveValue("From elsewhere");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("model: another provider is saved together with a model of its own", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { page } = ws;
  await ws.open("agents", margo);
  const card = page.locator("[data-model]");
  const change = page.getByRole("button", { name: "Change model" });
  const provider = page.getByLabel("Where its model comes from");
  const model = page.getByLabel("The model's id");
  const use = page.getByRole("button", { name: /^Use / });
  const stored = async () => {
    const { agent } = await ws.call("agent.get", { id: margo });
    return [agent.provider, agent.model];
  };
  await expect(card).toContainText("Claude Opus 5.5");
  await expect(card).toContainText("claude-opus-5-5");
  await change.click();
  // Looking through the list changes nothing.
  await page.getByRole("radio", { name: "Claude Opus 5.5" }).press("ArrowDown");
  await page.getByRole("radio", { name: /^Another model/ }).check();
  await expect(model).toHaveValue("");
  await provider.selectOption("openai");
  await model.fill("half-typed");
  await model.press("Escape");
  await expect(change).toBeFocused();
  await expect(card).toContainText("Claude Opus 5.5");
  expect(await stored()).toEqual(["anthropic", "claude-opus-5-5"]);

  await change.click();
  await page.getByRole("radio", { name: /^Another model/ }).check();
  await provider.selectOption("openai");
  await use.click();
  await expect(model).toHaveAttribute("aria-invalid", "true");
  await model.fill("sk-looks-like-a-key");
  await model.press("Enter");
  await expect(page.getByRole("alert")).toContainText("An API key doesn't");
  expect(await stored()).toEqual(["anthropic", "claude-opus-5-5"]);
  await model.fill("some-model");
  await model.press("Enter");
  await expect.poll(stored).toEqual(["openai", "some-model"]);
  await expect(card).toContainText("some-model");
  await expect(card).toContainText("from OpenAI");
});

test("sessions: the tree shows the newest few, and the project has them all", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { project } = await ws.project([margo]);
  for (let i = 1; i <= 10; i++)
    await ws.call("session.create", { project_id: project, title: `No. ${i}` });
  const { page } = ws;
  const sessions = page.locator(".tree .tree-session");
  await expect(sessions).toHaveCount(9);
  await expect(sessions.first()).toHaveText("No. 10");
  await expect(sessions.last()).toHaveText("2 more");
  await sessions.last().click();
  await expect(page.locator("main .session-track")).toHaveCount(10);
  // The one that is open is always in the tree.
  await page.getByRole("main").getByText("No. 1", { exact: true }).click();
  await expect(page.locator(".tree .tree-session[aria-current]")).toHaveText(
    "No. 1",
  );
});

test("sidebar: it scrolls only when there is more than fits, and the search stays", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { project, channel } = await ws.project([margo]);
  const { page } = ws;
  const sidebar = page.locator(".sidebar-inside");
  const search = sidebar.getByRole("button", { name: "Search" });
  /** How much of it is not in sight. */
  const hidden = () =>
    sidebar.evaluate((it) => it.scrollHeight - it.clientHeight);
  const add = (project: string, title: string) =>
    ws.call("session.create", { project_id: project, title });
  for (const title of ["One", "Two", "Three"]) await add(project, title);
  const sizes = [
    [1440, 900],
    [860, 600],
  ] as const;
  for (const [width, height] of sizes) {
    await toSize(ws, width, height);
    await ws.open("home");
    await expect(page.locator(".tree .tree-session")).toHaveCount(3);
    expect(await hidden(), `${width}`).toBe(0);
    for (const name of ["New project", "New channel"])
      await expect(sidebar.getByRole("link", { name })).toBeInViewport({
        ratio: 1,
      });
    // They are at the bottom, and not just below the last session.
    const [link, all] = await Promise.all([
      sidebar.getByRole("link", { name: "New channel" }).boundingBox(),
      sidebar.boundingBox(),
    ]);
    const end = (box: typeof all) => (box ? box.y + box.height : 0);
    expect(end(all) - end(link)).toBeLessThan(24);
    await ws.open("settings", "you");
    await expect(sidebar.getByRole("link", { name: "Links" })).toBeInViewport({
      ratio: 1,
    });
    expect(await hidden(), `settings, ${width}`).toBe(0);
  }

  // More than there is room for.
  for (const name of ["second", "third"]) {
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id: channel,
      name,
      workspace: { kind: "folder", path: await ws.folder(name) },
    });
    for (let i = 1; i <= 8; i++) await add(id, `${name} ${i}`);
  }
  await ws.open("home");
  await expect(page.locator(".tree .tree-session")).toHaveCount(19);
  // The list moves, and what is above and below it doesn't.
  expect(await hidden()).toBe(0);
  const last = page.locator(".tree .tree-session").last();
  await expect(last).not.toBeInViewport();
  await page.locator(".tree-list").hover();
  await page.mouse.wheel(0, 5_000);
  await expect(last).toBeInViewport({ ratio: 1 });
  await expect(search).toBeInViewport({ ratio: 1 });
  await expect(
    sidebar.getByRole("link", { name: "New channel" }),
  ).toBeInViewport({ ratio: 1 });
});

test("new_project: each thing that is refused is said at its own field", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  await ws.project([margo]);
  const inside = join(ws.folders, "shop", "inside");
  await mkdir(inside);
  await ws.folderDialog(inside);
  const { page } = ws;
  await ws.open("projects", "new-project");
  await page.getByRole("radio", { name: "A folder" }).check();
  await page.getByRole("button", { name: "Choose folder" }).click();
  await expect(page.locator(".path")).toHaveText(inside);
  const name = page.getByLabel("Project name");
  await expect(name).toHaveValue("inside");
  await name.fill("");
  await page.getByRole("button", { name: "Create project" }).click();
  await expect(page.getByRole("alert")).toHaveText("It needs a name.");
  await expect(name).toBeFocused();
  await name.fill("inner");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText(
    "Another project uses this folder",
  );
});
