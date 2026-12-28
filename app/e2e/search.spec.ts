// Command and K: opening and closing it, what is on top, what each result shows
// and does, and that nothing in it runs, hides or leaves the Mac.

import { chmod, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import {
  type Message,
  SETTINGS,
  type SettingInfo,
  type SettingKey,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { addDocument, creates, textOn } from "./documents.ts";
import { TEST_ENGINE } from "./goober.ts";
import { readNetworkLog } from "./leaks.ts";
import { installTool, Run, TOOL } from "./tools.ts";
import {
  checkout,
  expect,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const search = (page: Page) => page.locator("dialog.search");
const field = (page: Page) => page.getByRole("combobox", { name: "Search" });
const rows = (page: Page) => search(page).getByRole("option");
const row = (page: Page, name: string | RegExp) =>
  rows(page).filter({ hasText: name });
/** The one that Return is about. */
const chosen = (page: Page) =>
  search(page).locator('[role="option"][aria-selected="true"]');
const beside = (page: Page) => search(page).getByLabel("Preview");
/** What the bottom says that Return does. */
const does = (page: Page) => search(page).locator(".search-does");
const tab = (page: Page, name: string) =>
  search(page)
    .getByRole("group", { name: "Show only" })
    .getByRole("button", { name, exact: true });
const hash = (page: Page) => page.evaluate(() => location.hash);
const composer = (page: Page) =>
  page.locator(".talk").getByRole("textbox", { name: /^Message/ });

async function openSearch(page: Page): Promise<void> {
  await page.keyboard.press("Meta+K");
  await expect(field(page)).toBeFocused();
}

/** Type it as somebody would, in place of what was there. */
async function type(page: Page, words: string): Promise<void> {
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Meta+A");
  await page.keyboard.type(words);
}

/** A session with these words in it, once each. */
async function say(
  ws: Workspace,
  session: string,
  ...texts: string[]
): Promise<Message[]> {
  for (const text of texts) {
    await ws.script([{ text: [`Answer to: ${text}`] }]);
    await ws.call("session.send_message", { session_id: session, text });
    await ws.quiet(session);
  }
  return (await ws.quiet(session)).messages;
}

const put = async (
  ws: Workspace,
  look: Partial<Record<SettingKey, unknown>>,
): Promise<void> => {
  for (const [key, value] of Object.entries(look))
    await ws.call("settings.set", { key, value } as never);
};
const setting = async (ws: Workspace, key: SettingKey): Promise<unknown> =>
  ((await ws.call("settings.get", { keys: [key] })) as Record<string, unknown>)[
    key
  ];

test("search_open_close: from every screen, and back to where one was", async ({
  ws,
}) => {
  // With an answer Home has a field to write in, and not what is left to do.
  const { session } = await ws.answered();
  const { page } = ws;
  const places: [string[], () => Locator][] = [
    [["projects", "session", session], () => composer(page)],
    [["home"], () => page.locator(".home-card textarea")],
    [["settings", "appearance"], () => page.getByRole("radio").first()],
    [["agents"], () => page.getByRole("link", { name: "New agent" }).first()],
  ];
  for (const [place, at] of places) {
    await ws.open(...place);
    await at().focus();
    if (place[0] !== "settings" && place[0] !== "agents")
      await page.keyboard.type("Half a ");
    const before = await hash(page);
    await openSearch(page);
    await expect(search(page)).toBeVisible();
    await page.keyboard.type("x");
    await page.keyboard.press("Escape");
    await expect(search(page)).toHaveCount(0);
    await expect(at(), place.join()).toBeFocused();
    expect(await hash(page)).toBe(before);
    // The keys that opened it close it as well.
    await openSearch(page);
    // Nothing of the last time is there.
    await expect(field(page)).toHaveValue("");
    await page.keyboard.press("Meta+K");
    await expect(search(page)).toHaveCount(0);
    await expect(at(), place.join()).toBeFocused();
    // Without a moment in between.
    await openSearch(page);
    await page.keyboard.press("Escape");
    await openSearch(page);
    await page.keyboard.press("Escape");
    await expect(at(), place.join()).toBeFocused();
  }
  await ws.open("projects", "session", session);
  await expect(composer(page)).toHaveValue("Half a ");
});

test("search_open_close: with the mouse, and from the menu of the Mac", async ({
  ws,
}) => {
  const { session } = await ws.talk();
  await ws.open("projects", "session", session);
  const { page } = ws;
  const button = page.getByRole("button", { name: "Search" });
  await expect(button).toHaveCount(1);
  await button.click();
  await expect(field(page)).toBeFocused();
  await search(page)
    .getByRole("button", { name: /^Close/ })
    .click();
  await expect(search(page)).toHaveCount(0);
  await expect(button).toBeFocused();

  await button.click();
  await expect(search(page)).toBeVisible();
  // Inside it, a press that ends on nothing closes nothing.
  await search(page).locator(".search-top").click();
  await expect(search(page)).toBeVisible();
  await page.mouse.click(5, 300);
  await expect(search(page)).toHaveCount(0);

  const choose = () =>
    ws.goober.app.evaluate(({ Menu }) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById("search");
      item?.click();
      return [item?.label, item?.accelerator];
    });
  expect(await choose()).toEqual(["Search", "Command+K"]);
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Escape");

  // Where the list of sessions has no room, the top bar has it.
  await toSize(ws, 480, 400);
  await expect(button).toHaveCount(1);
  await button.click();
  await expect(field(page)).toBeFocused();
});

test("search_open_close: not over a question, which says why", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.open("settings", "keys");
  const { page } = ws;
  await page
    .locator('[data-setting-id="keys.anthropic"]')
    .getByRole("button", { name: "Remove" })
    .click();
  const question = page.getByRole("dialog");
  await expect(question).toContainText("Remove");
  await page.keyboard.press("Meta+K");
  await expect(question.getByRole("alert")).toHaveText(
    "Search opens once this is closed.",
  );
  await expect(search(page)).toHaveCount(0);
  await question.getByRole("button", { name: "Cancel" }).click();
  await expect(question).toHaveCount(0);
  await openSearch(page);
  await page.keyboard.press("Escape");
  expect(await ws.call("secrets.exists", { provider: "anthropic" })).toEqual({
    exists: true,
  });
});

test("search_results_grouping: the best first, then by kind, in the same order twice", async ({
  ws,
}) => {
  const { session, project, margo } = await ws.talk("Payment step");
  await say(ws, session, "Should the payment step save cards?");
  for (const title of ["Payment terms", "The payment page is slow", "Refunds"])
    await ws.call("session.create", { project_id: project, title });
  await ws.call("project.create", {
    agent_reading: false,
    channel_id: (
      await ws.call("channel.create", {
        name: "Payments",
        agents: [margo],
      })
    ).id,
    name: "payment-api",
    workspace: { kind: "folder", path: await ws.folder("payment-api") },
  });
  const { page } = ws;
  await openSearch(page);
  await type(page, "payment");
  await expect(chosen(page)).toContainText("Payments");
  const headings = search(page).locator(".search-heading");
  await expect(headings).toHaveText([
    "Best match",
    "Sessions",
    "Projects",
    "Messages",
    "Actions",
  ]);
  // What Return does is on the button and at the bottom, in the same words.
  await expect(does(page)).toHaveText("Open channel");
  await expect(beside(page).getByRole("button")).toHaveText("Open channel");

  // Underlined, so that it is not only another color.
  const marks = row(page, "Payment terms").locator("mark");
  await expect(marks).toHaveText(["Payment"]);
  const lines = await search(page)
    .locator("mark")
    .evaluateAll((all) =>
      all.map((mark) => getComputedStyle(mark).textDecorationLine),
    );
  expect(new Set(lines)).toEqual(new Set(["underline"]));

  const before = await rows(page).allInnerTexts();
  expect(before.length).toBeGreaterThan(5);
  await type(page, "refunds");
  await expect(chosen(page)).toContainText("Refunds");
  await type(page, "payment");
  await expect(chosen(page)).toContainText("Payments");
  await expect.poll(() => rows(page).allInnerTexts()).toEqual(before);
});

test("search_settings_synonyms: a setting by the word that people use", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  await openSearch(page);
  await type(page, "dark mode");
  await expect(chosen(page)).toContainText("Colors");
  await expect(chosen(page)).toContainText("also known as dark mode");
  await page.keyboard.press("Enter");
  await expect(search(page)).toHaveCount(0);
  await expect(page.locator('[data-setting-id="look.palette"]')).toBeVisible();
  await expect
    .poll(() => hash(page))
    .toBe("#/settings/appearance/look.palette");

  // A limit of money has its own page with its own words, also from where it is.
  for (const _ of ["from elsewhere", "from there"]) {
    await openSearch(page);
    await type(page, "dollars a day");
    await expect(chosen(page)).toContainText(
      "Stop after so many dollars a day",
    );
    await expect(does(page)).toHaveText("Open in Settings");
    await page.keyboard.press("Enter");
    await expect(search(page)).toHaveCount(0);
    const limit = page.locator('[data-setting-id="limits.daily_stop"]');
    await expect(limit).toBeInViewport();
    await expect
      .poll(() => limit.evaluate((it) => it.contains(document.activeElement)))
      .toBe(true);
  }

  // The same words lead there as before the page had this name.
  await openSearch(page);
  await type(page, "spending limits");
  await expect(chosen(page)).toContainText("Limits");
  await page.keyboard.press("Escape");

  // Where somebody signs in with a plan, and where a key goes.
  await openSearch(page);
  await type(page, "sign in");
  await expect(chosen(page)).toContainText("Models and keys");
  await expect(chosen(page)).toContainText("also known as sign in");

  // One letter is missing. It is a guess, so it says so.
  await type(page, "new sesion");
  await expect(
    search(page).getByRole("group", { name: "Did you mean" }),
  ).toBeVisible();
  await expect(chosen(page)).toContainText("New session");
  await expect(rows(page).last()).toContainText('about "new sesion"');
});

test("search_flip_toggle: Return turns a small switch on and off, and nothing else", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  await openSearch(page);
  await type(page, "animation");
  await expect(chosen(page)).toContainText("Animate the home picture");
  await expect(chosen(page).locator(".search-switch")).toContainText("On");
  await expect(does(page)).toHaveText("Turn off");
  await page.keyboard.press("Enter");
  await expect(chosen(page).locator(".search-switch")).toContainText("Off");
  await expect(does(page)).toHaveText("Turn on");
  await expect.poll(() => setting(ws, "look.home_animate")).toBe(false);
  await expect(beside(page).getByRole("checkbox")).not.toBeChecked();
  await page.keyboard.press("Enter");
  await expect.poll(() => setting(ws, "look.home_animate")).toBe(true);
  // It stays, with the keyboard in the field.
  await expect(field(page)).toBeFocused();

  // Whether Goober tells somebody that it stopped is more than a look.
  const before = await setting(ws, "notify.limit");
  await type(page, "limit is reached");
  await expect(chosen(page)).toContainText("A limit is reached");
  await expect(chosen(page).locator(".search-switch")).toHaveCount(0);
  await expect(does(page)).toHaveText("Open in Settings");
  await page.keyboard.press("Enter");
  await expect
    .poll(() => hash(page))
    .toBe("#/settings/notifications/notify.limit");
  expect(await setting(ws, "notify.limit")).toEqual(before);
});

test("search_flip_toggle: a change that never arrived is not shown as made", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  await openSearch(page);
  await type(page, "animation");
  await expect(does(page)).toHaveText("Turn off");
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  await page.keyboard.press("Enter");
  process.kill(pid, "SIGKILL");
  await expect(search(page).getByRole("alert")).toContainText(
    "this may or may not have worked",
  );
  await expect(chosen(page).locator(".search-switch")).toContainText("On");
  await ws.goober.connected();
  expect(await setting(ws, "look.home_animate")).toBe(true);
});

test("search_preview_pane: each kind shows what it is", async ({ ws }) => {
  const { session, project, margo } = await ws.talk("Payment step");
  await say(ws, session, "Should it save **cards** by default?");
  await ws.call("project.update", { id: project, purpose: "Where people pay" });
  const folder = await checkout(ws, "docs");
  await writeFile(join(folder, "refund-policy.md"), "Text\n");
  const { id: channel } = await ws.call("channel.create", {
    name: "Writing",
    agents: [margo],
  });
  const { workspace } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name: "docs",
    workspace: { kind: "folder", path: folder },
  });
  await ws.goober.call("workspace.changes", {
    workspace_id: workspace.id,
    compare: "uncommitted",
  });
  const { page } = ws;
  await openSearch(page);
  const shows = async (
    words: string,
    kind: string,
    heading: string,
    ...texts: string[]
  ) => {
    await type(page, words);
    await expect(chosen(page), words).toHaveAttribute("data-kind", kind);
    await expect(beside(page).getByRole("heading").first()).toHaveText(heading);
    for (const text of texts) await expect(beside(page)).toContainText(text);
  };
  await shows("payment", "session", "Payment step", "checkout", "Answer to");
  await expect(beside(page)).toContainText("Margo");
  await shows("save cards", "message", "Payment step", "checkout");
  // As the conversation shows it, with the words that were looked for.
  await expect(beside(page).locator("strong")).toHaveText("cards");
  await expect
    .poll(() =>
      page.evaluate(() =>
        [...(CSS.highlights.get("search-found") ?? [])].map((range) =>
          String(range),
        ),
      ),
    )
    .toEqual(["save", "cards"]);
  await shows(
    "checkout",
    "project",
    "checkout",
    "Where people pay",
    "Payment step",
  );
  await shows("growth", "channel", "Growth", "checkout");
  await shows("margo", "agent", "Margo", "Asks what breaks.", "Anthropic");
  await shows(
    "refund-policy",
    "file",
    "refund-policy.md",
    "docs",
    "No session is open in this project",
  );
  await expect(does(page)).toHaveText("Open its project");
  await shows("interface size", "setting", "Interface size", "Appearance");
});

/** A project with a file that the search knows. */
async function withFile(ws: Workspace, margo: string) {
  const folder = await checkout(ws, "docs");
  const file = join(folder, "refund-policy.md");
  await writeFile(file, "Thirty days\n");
  const { id: channel } = await ws.call("channel.create", {
    name: "Writing",
    agents: [margo],
  });
  const { id: project, workspace } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name: "docs",
    workspace: { kind: "folder", path: folder },
  });
  await ws.goober.call("workspace.changes", {
    workspace_id: workspace.id,
    compare: "uncommitted",
  });
  // The list of what there is gets to the index after the answer.
  await expect
    .poll(
      async () =>
        (await ws.call("search.query", { text: "refund-policy" })).groups,
    )
    .toHaveLength(1);
  return { file, project };
}

test("search_opens_file_tab: in the session one is in, or in the one used last", async ({
  ws,
}) => {
  const { session: other, margo } = await ws.talk("Payment step");
  const { project } = await withFile(ws, margo);
  const { page } = ws;
  const tabs = page.locator(".tab-bar [role=tab]");
  const find = async (words: string) => {
    await openSearch(page);
    await type(page, words);
    await expect(chosen(page)).toHaveAttribute("data-kind", "file");
  };

  // There is no session for its tab yet, so it leads to the project and says so.
  await find("refund-policy");
  await expect(does(page)).toHaveText("Open its project");
  await page.keyboard.press("Enter");
  await expect
    .poll(() => hash(page))
    .toContain(`#/projects/project/${project}`);

  const make = async (title: string) =>
    (await ws.call("session.create", { project_id: project, title })).id;
  const [first, second] = [await make("Used last"), await make("Newer")];
  await ws.open("projects", "session", first);
  await expect(tabs).toHaveCount(1);
  await ws.open("projects", "session", other);
  await expect(tabs).toHaveCount(1);
  await find("refund-policy");
  await expect(does(page)).toHaveText("Open file");
  await expect(beside(page)).toContainText(
    "Goober finds files by their name, and not by what is in them.",
  );
  await page.keyboard.press("Enter");
  await expect(search(page)).toHaveCount(0);
  await expect(tabs.nth(1)).toContainText("refund-policy.md");
  await expect(tabs.nth(1)).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Thirty days")).toBeVisible();
  expect(await hash(page)).toContain(`#/projects/session/${first}/file/`);

  // In the session of the same project that is on the screen, and once.
  await ws.open("projects", "session", second);
  await expect(page.locator("main h1")).toHaveText("Newer");
  for (const _ of ["opens it", "goes to it"]) {
    await find("refund-policy");
    await page.keyboard.press("Enter");
    await expect(tabs).toHaveCount(2);
    await expect(tabs.nth(1)).toHaveAttribute("aria-selected", "true");
    expect(await hash(page)).toContain(`#/projects/session/${second}/file/`);
    await tabs.first().click();
  }
});

test("search_finds_files: at once, and first those of the project one is in", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const folder = await checkout(ws, "shop");
  await writeFile(join(folder, "refund-policy.md"), "Thirty days\n");
  await git(folder, "add", ".");
  await git(folder, "commit", "-qm", "policy");
  const { repository } = await ws.call("repository.add", {
    main_path: folder,
  });
  const { id: channel } = await ws.call("channel.create", {
    name: "Writing",
    agents: [margo],
  });
  const sessions: string[] = [];
  for (const name of ["First copy", "Second copy"]) {
    const { id: project } = await ws.call("project.create", {
      agent_reading: false,
      channel_id: channel,
      name,
      workspace: {
        kind: "worktree",
        repository_id: repository.id,
        setup: "skip",
      },
    });
    const made = { project_id: project, title: `Work on ${name}` };
    sessions.push((await ws.call("session.create", made)).id);
  }
  // Nobody has looked at a change in either of them.
  const { page } = ws;
  for (const [at, name] of ["First copy", "Second copy"].entries()) {
    await ws.open("projects", "session", sessions[at] ?? "");
    await expect(page.locator("main h1")).toHaveText(`Work on ${name}`);
    await openSearch(page);
    await type(page, "refund pol");
    await expect(chosen(page)).toHaveAttribute("data-kind", "file");
    await expect(beside(page)).toContainText(name);
    await expect(does(page)).toHaveText("Open file");
    await page.keyboard.press("Enter");
    await expect(page.getByText("Thirty days")).toBeVisible();
  }

  await openSearch(page);
  await tab(page, "Files").click();
  await type(page, "zebra");
  await expect(search(page)).toContainText(
    "Goober looks in Second copy first, then in other projects where you have searched.",
  );
});

test("search_opens_file_tab: one that is gone since is said to be gone", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const { file, project } = await withFile(ws, margo);
  await ws.call("session.create", { project_id: project, title: "Refunds" });
  const { page } = ws;
  await openSearch(page);
  await type(page, "refund-policy");
  await expect(does(page)).toHaveText("Open file");
  await rm(file);
  await page.keyboard.press("Enter");
  await expect(page.locator(".toast")).toContainText(
    "refund-policy.md isn't there any more.",
  );
  await expect(page.locator(".tab-bar [role=tab]")).toHaveCount(1);
});

test("search_actions: a tool, a terminal and a project begin where they are named", async ({
  ws,
}) => {
  await installTool(ws);
  await ws.onboard();
  const { id: channel } = await ws.call("channel.create", { name: "Growth" });
  const folder = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path: folder });
  const { repository: docs } = await ws.call("repository.add", {
    main_path: await checkout(ws, "docs"),
  });
  const { id: project } = await ws.call("project.create", {
    agent_reading: false,
    channel_id: channel,
    name: "Gift cards",
    workspace: {
      kind: "worktree",
      repository_id: repository.id,
      setup: "skip",
    },
  });
  await expect
    .poll(
      async () =>
        (await ws.call("project.get", { id: project })).workspace.state,
    )
    .toBe("ready");
  const { page } = ws;
  const runs = async () => (await ws.call("coding_run.list", {})).items;

  await openSearch(page);
  await type(page, "gift");
  await expect(chosen(page)).toHaveAttribute("data-kind", "project");
  await expect(row(page, `Start ${TOOL} in Gift cards`)).toContainText(
    "On the branch goober/gift-cards.",
  );
  await expect(row(page, "New terminal in Gift cards")).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  await type(page, "start claude gift");
  await expect(chosen(page)).toContainText(`Start ${TOOL} in Gift cards`);
  await expect(does(page)).toHaveText(`Start ${TOOL}`);
  expect(await runs()).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(search(page)).toHaveCount(0);
  await expect.poll(async () => (await runs()).length).toBe(1);
  const [run] = await runs();
  expect(run?.project_id).toBe(project);
  await expect
    .poll(() => hash(page))
    .toBe(`#/projects/session/${run?.session_id}/run/${run?.id}`);

  // What runs is found by what it says that it works on, and by its tool.
  await ws.open("home");
  await expect.poll(async () => (await runs())[0]?.terminal_id).toBeTruthy();
  const [started] = await runs();
  if (started === undefined) throw new Error("nothing runs");
  const tool = await new Run(ws, started).ready();
  await tool.print("\u001b]0;\u2733 Codes that nobody can guess\u0007");
  await openSearch(page);
  await type(page, "codes guess");
  await expect(chosen(page)).toHaveAttribute("data-kind", "running");
  await expect(chosen(page)).toContainText("Codes that nobody can guess");
  await expect(chosen(page)).toContainText(`${TOOL} in Gift cards`);
  await expect(does(page)).toHaveText("Go to it");
  expect(await violations(page)).toEqual([]);
  await type(page, TOOL);
  await expect(row(page, "Codes that nobody can guess")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await openSearch(page);
  await type(page, "codes guess");
  await expect(chosen(page)).toHaveAttribute("data-kind", "running");
  await page.keyboard.press("Enter");
  await expect
    .poll(() => hash(page))
    .toBe(`#/projects/session/${run?.session_id}/run/${run?.id}`);
  await expect(page.locator(".tab-bar [role=tab]")).toHaveCount(2);

  // The terminal goes where the tool is.
  await openSearch(page);
  await type(page, "terminal gift");
  await expect(does(page)).toHaveText("Open a terminal");
  await page.keyboard.press("Enter");
  await expect(page.locator(".tab-bar [role=tab]")).toHaveCount(3);
  await expect
    .poll(() => hash(page))
    .toContain(`#/projects/session/${run?.session_id}/terminal/`);

  // Another project asks for its name first.
  await openSearch(page);
  await type(page, "new project docs");
  await expect(chosen(page)).toContainText("New project in docs");
  await page.keyboard.press("Enter");
  await expect(page.locator(".page h1")).toHaveText("New project");
  await expect(page.getByLabel("Repository", { exact: true })).toHaveValue(
    docs.id,
  );
  expect((await ws.call("project.list", {})).items).toHaveLength(1);
});

test("search_preview_pane: a palette from the preview is the real one", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  const ground = () =>
    page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await openSearch(page);
  await type(page, "dark mode");
  await expect(chosen(page)).toContainText("Colors");
  const before = await ground();
  await page.keyboard.press("ArrowRight");
  await expect(
    beside(page).getByRole("radio", { checked: true }),
  ).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect.poll(() => setting(ws, "look.palette")).toBe("midnight");
  await expect.poll(ground).not.toBe(before);
  await expect(
    beside(page).getByRole("radio", { checked: true }),
  ).toBeFocused();
  // Whoever goes on typing there means the field.
  await page.keyboard.type("s");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("dark modes");
  await page.keyboard.press("Escape");
  await expect(search(page)).toHaveCount(0);
  expect(await setting(ws, "look.palette")).toBe("midnight");
});

test("search_preview_pane: a narrow window has the list alone", async ({
  ws,
}) => {
  await ws.talk("Payment step");
  const { page } = ws;
  for (const [width, height] of [
    [899, 600],
    [480, 400],
  ] as const) {
    await toSize(ws, width, height);
    await openSearch(page);
    await type(page, "payment");
    await expect(chosen(page)).toContainText("Payment step");
    await expect(chosen(page)).toBeInViewport({ ratio: 1 });
    await expect(beside(page)).toHaveCount(0);
    await expect(search(page)).not.toContainText("into the preview");
    // Nothing is wider than the window.
    expect(
      await page.evaluate(() => document.body.scrollWidth - innerWidth),
    ).toBe(0);
    const { x, width: wide } = (await search(page)
      .locator(".search-panel")
      .boundingBox()) as { x: number; width: number };
    expect(x).toBeGreaterThanOrEqual(0);
    expect(x + wide).toBeLessThanOrEqual(width);
    await page.keyboard.press("Escape");
  }
  await toSize(ws, 900, 600);
  await openSearch(page);
  await type(page, "payment");
  await expect(beside(page)).toBeVisible();
});

test("search_keyboard: everything without the mouse", async ({ ws }) => {
  const { session, project } = await ws.talk("Payment step");
  await say(ws, session, "Should the payment step save cards?");
  const { id: terms } = await ws.call("session.create", {
    project_id: project,
    title: "Payment terms",
  });
  const { page } = ws;
  await openSearch(page);
  // Something useful is there before anything is typed.
  await expect(row(page, "Payment step")).toHaveCount(1);
  await expect(row(page, "New project")).toHaveCount(1);

  await type(page, "payment");
  await expect(rows(page).first()).toContainText("Payment step");
  await expect(rows(page).nth(1)).toContainText("Payment terms");
  await expect(chosen(page)).toContainText("Payment step");
  // The field says which one is chosen, for who can't see it.
  const said = async () => {
    const id = await field(page).getAttribute("aria-activedescendant");
    return page.locator(`[id="${id}"]`).innerText();
  };
  expect(await said()).toContain("Payment step");
  await page.keyboard.press("ArrowDown");
  await expect(chosen(page)).toContainText("Payment terms");
  expect(await said()).toContain("Payment terms");
  await page.keyboard.press("ArrowUp");
  await expect(chosen(page)).toContainText("Payment step");
  // Around the end.
  await page.keyboard.press("ArrowUp");
  await expect(rows(page).last()).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("ArrowDown");
  await expect(rows(page).first()).toHaveAttribute("aria-selected", "true");

  // Tab goes from kind to kind and never out of the field.
  await page.keyboard.press("Tab");
  await expect(tab(page, "Sessions")).toHaveAttribute("aria-pressed", "true");
  await expect(rows(page)).toHaveCount(2);
  await expect(field(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(tab(page, "Messages")).toHaveAttribute("aria-pressed", "true");
  await expect(rows(page).first()).toContainText("save cards");
  await page.keyboard.press("Shift+Tab");
  await expect(tab(page, "Sessions")).toHaveAttribute("aria-pressed", "true");
  await expect(field(page)).toHaveValue("payment");
  // With nothing left to delete, Backspace takes the kind away.
  await page.keyboard.press("Meta+A");
  await page.keyboard.press("Backspace");
  await expect(tab(page, "Sessions")).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Backspace");
  await expect(tab(page, "All")).toHaveAttribute("aria-pressed", "true");

  await type(page, "payment terms");
  await expect(chosen(page)).toContainText("Payment terms");
  await page.keyboard.press("Enter");
  await expect(search(page)).toHaveCount(0);
  await expect.poll(() => hash(page)).toBe(`#/projects/session/${terms}`);
  await expect(composer(page)).toBeFocused();
});

test("search_keyboard: Return goes to a message, wherever one is", async ({
  ws,
}) => {
  const { session, project } = await ws.talk("Payment step");
  const [first] = await say(
    ws,
    session,
    "Should it save cards?",
    "And points?",
  );
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Another one",
  });
  const { page } = ws;
  // Another session is on the screen, and then this one, and then none.
  for (const place of [
    ["projects", "session", other],
    ["projects", "session", session],
    ["home"],
  ]) {
    await ws.open(...place);
    await openSearch(page);
    await type(page, "save cards");
    await expect(chosen(page)).toContainText("Should it save cards?");
    await expect(does(page)).toHaveText("Go to message");
    await page.keyboard.press("Enter");
    await expect(search(page)).toHaveCount(0);
    await expect
      .poll(() => hash(page), place.join())
      .toBe(`#/projects/session/${session}`);
    const there = page.locator(`[data-message="${first?.id}"]`);
    await expect(there).toBeFocused();
    await expect(there).toBeInViewport();
  }
});

test("search_keyboard: Return before the list waits for it, and only goes to places", async ({
  ws,
}) => {
  const { session } = await ws.talk("Payment step");
  const { page } = ws;
  const pid = (await ws.goober.enginePid()) as number;
  await openSearch(page);
  await expect(row(page, "Payment step")).toHaveCount(1);
  // The engine says nothing until both keys were pressed.
  process.kill(pid, "SIGSTOP");
  try {
    await type(page, "payment step");
    await page.keyboard.press("Enter");
    // What the app finds by itself is not all, so it goes on waiting.
    await expect(search(page)).toContainText("Still looking.");
    await page.keyboard.press("Enter");
  } finally {
    process.kill(pid, "SIGCONT");
  }
  await expect(search(page)).toHaveCount(0);
  await expect.poll(() => hash(page)).toBe(`#/projects/session/${session}`);

  // A switch is not turned by somebody who has not seen which one it is.
  await openSearch(page);
  process.kill(pid, "SIGSTOP");
  try {
    await type(page, "animation");
    await page.keyboard.press("Enter");
  } finally {
    process.kill(pid, "SIGCONT");
  }
  await expect(chosen(page)).toContainText("Animate the home picture");
  await expect(does(page)).toHaveText("Turn off");
  expect(await setting(ws, "look.home_animate")).toBe(true);
});

test("search_results_grouping: what is chosen stays when more comes", async ({
  ws,
}) => {
  await ws.talk("Colors of the shop");
  const { page } = ws;
  await openSearch(page);
  const pid = (await ws.goober.enginePid()) as number;
  process.kill(pid, "SIGSTOP");
  try {
    await type(page, "color");
    await expect(search(page)).toContainText("Still looking.");
    await expect(chosen(page)).toContainText("Settings, Appearance");
  } finally {
    process.kill(pid, "SIGCONT");
  }
  const before = await chosen(page).getAttribute("id");
  await expect(row(page, "Colors of the shop")).toHaveCount(1);
  await expect(search(page)).not.toContainText("Still looking.");
  expect(await chosen(page).getAttribute("id")).toBe(before);
});

/** An engine that can be kept from starting again. */
async function stoppable(ws: Workspace): Promise<{
  engine: string;
  stop(): Promise<void>;
  go(): Promise<void>;
}> {
  const [engine, down] = [join(ws.folders, "engine"), join(ws.folders, "down")];
  await writeFile(
    engine,
    `#!/bin/sh\n[ -e '${down}' ] && exit 1\nexec '${TEST_ENGINE}' "$@"\n`,
  );
  await chmod(engine, 0o755);
  return {
    engine,
    stop: async () => {
      await writeFile(down, "");
      await ws.goober.stopEngine("SIGKILL");
    },
    go: () => rm(down),
  };
}

test("search_local_only: nothing leaves the Mac, and without the engine there is still something", async ({
  ws,
}) => {
  const { session } = await ws.talk("Payment step");
  await say(ws, session, "Should it save cards?");
  const { goober } = ws;
  const sent = (await ws.requests()).length;
  await goober.close();
  await goober.stopEngine();
  const { engine, stop, go } = await stoppable(ws);
  const log = join(goober.dir, "network.json");
  await goober.launch({
    engine,
    switches: [`--log-net-log=${log}`, "--net-log-capture-mode=Everything"],
  });
  await goober.connected();
  const { page } = ws;
  await openSearch(page);
  for (const words of ["payment", "save cards", "margo", "dark mode"]) {
    await type(page, words);
    await expect(rows(page).first()).toBeVisible();
    await expect(beside(page).getByRole("heading").first()).toBeVisible();
  }
  expect(sent).toBeGreaterThan(0);
  expect((await ws.requests()).length).toBe(0);

  await stop();
  await expect(search(page)).toContainText(
    "Goober's engine isn't running right now",
  );
  // The app has its settings, its actions and every name, and nothing to say
  // about the rest.
  await type(page, "payment");
  await expect(chosen(page)).toContainText("Payment step");
  await expect(does(page)).toHaveText("Open session");
  await type(page, "margo");
  await expect(chosen(page)).toContainText("Agent @margo");
  await type(page, "dark mode");
  await expect(chosen(page)).toContainText("Colors");
  await type(page, "new project");
  await expect(chosen(page)).toContainText("New project");
  await expect(search(page)).toContainText("isn't running right now");
  await type(page, "zebra");
  await expect(search(page)).not.toContainText("Nothing matches");
  await expect(rows(page)).toHaveCount(0);

  // The rest comes by itself.
  await type(page, "save cards");
  await go();
  await expect(row(page, "You in")).toContainText(["Should it save cards?"]);
  await expect(search(page)).not.toContainText("isn't running right now");

  await goober.close();
  const { events, names, addresses } = await readNetworkLog(log);
  expect(events).toBeGreaterThan(0);
  expect([...names]).toEqual([]);
  expect([...addresses]).toEqual([]);
});

test("search_local_only: nothing found is said with what one can do", async ({
  ws,
}) => {
  await ws.talk("Payment step");
  const { page } = ws;
  const sent = (await ws.requests()).length;
  await openSearch(page);
  await type(page, "zebra crossing");
  await expect(search(page)).toContainText('Nothing matches "zebra crossing"');
  // It is there and not chosen: Return alone begins nothing.
  await expect(rows(page)).toHaveCount(1);
  await expect(chosen(page)).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(search(page)).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await expect(does(page)).toHaveText("Put it in the message box");
  await page.keyboard.press("Enter");
  await expect(search(page)).toHaveCount(0);
  const box = page.locator(".home-card textarea");
  await expect(box).toHaveValue("zebra crossing");
  await expect(box).toBeFocused();
  expect((await ws.requests()).length).toBe(sent);
  expect((await ws.call("session.list", {})).items).toHaveLength(1);

  await openSearch(page);
  await type(page, "...");
  await expect(search(page)).toContainText(
    "Type a letter or a number to look for something.",
  );
  await type(page, "one two three four five six seven eight nine");
  await expect(search(page)).toContainText("Only the first 8 words count.");
});

test("search_shows_plan_documents: by title and text, with the writer, until one is deleted for good", async ({
  ws,
}) => {
  const { session, margo } = await ws.talk("Payment step");
  const { page } = ws;
  const intro = "We begin with a few people, and then with all of them.\n";
  const plan = await addDocument(
    ws,
    session,
    "Rollout",
    `${intro}\nThe **quagga** flag turns it on.\n`,
  );
  const old = await addDocument(ws, session, "First idea", "No quagga yet.\n");
  await ws.call("docs.archive", { id: old.id });
  const gone = await addDocument(ws, session, "Wrong", "A quagga, really.\n");
  await ws.call("agent.set_plan_documents", { id: margo, on: true });
  await ws.script([
    creates("Support", "They ask for the quagga number.\n"),
    { text: ["Done."] },
  ]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "What does support need?",
  });
  await ws.quiet(session);

  await ws.open("home");
  await openSearch(page);
  const status = search(page).getByRole("status");
  await type(page, "quagga");
  await expect(rows(page)).toHaveCount(4);
  await expect(status).toHaveText("4 results.");
  await expect(row(page, "Rollout")).toContainText(
    /Plan by you in \u2068Payment step\u2069: .*The quagga flag turns it on\./,
  );
  await expect(row(page, "Rollout").locator("mark")).toHaveText("quagga");
  await expect(row(page, "Support")).toContainText(
    "Plan by \u2068Margo\u2069 in \u2068Payment step\u2069: They ask for the quagga number.",
  );
  await expect(row(page, "First idea")).toContainText("Archived");
  await expect(row(page, "Wrong")).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  // Deleted for good, it is gone while somebody looks for it.
  await ws.call("docs.purge", { id: gone.id });
  await type(page, "quagg");
  await expect(rows(page)).toHaveCount(3);
  await expect(row(page, "Wrong")).toHaveCount(0);

  await tab(page, "Plans").click();
  await expect(status).toHaveText("3 plans.");
  await type(page, "rollout");
  await expect(chosen(page)).toContainText("Rollout");
  await expect(does(page)).toHaveText("Open plan");
  await expect(beside(page).getByRole("heading").first()).toHaveText("Rollout");
  await expect(beside(page)).toContainText(
    "Plan in \u2068Payment step\u2069 in \u2068checkout\u2069",
  );
  await expect(beside(page)).toContainText("Version 1 by you");
  await expect(beside(page)).toContainText("The quagga flag turns it on.");
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(textOn(page)).toContainText("The quagga flag turns it on.");
  expect(await hash(page)).toBe(
    `#/projects/session/${session}/plan/doc/${plan.id}`,
  );

  // What is out of the way opens as well, and only to be read.
  await openSearch(page);
  await type(page, "first idea");
  await expect(chosen(page)).toContainText("First idea");
  await page.keyboard.press("Enter");
  await expect(textOn(page)).toContainText("No quagga yet.");
  await expect(page.locator(".plan")).toContainText("In the archive");
  await expect(page.getByRole("button", { name: /^Edit / })).toHaveCount(0);
});

/** Something of everything, and nothing of it can be read. */
const UNREADABLE = {
  "look.palette": "own",
  "look.own_base": "#ffffff",
  "look.own_track": "#ffffff",
  "look.size": 12,
  "look.strip": "bottom",
  "look.session_side": "right",
} as const;

for (const word of ["standard", "reset", "look"])
  test(`search_back_to_standard_look: found by "${word}" where nothing can be read`, async ({
    ws,
  }) => {
    await ws.onboard();
    await put(ws, UNREADABLE);
    const { page } = ws;
    const palette = page.locator("html");
    await expect(palette).toHaveAttribute("data-palette", "own");
    await openSearch(page);
    await type(page, word);
    const back = row(page, "Back to the standard look");
    await expect(back).toHaveCount(1);
    while ((await back.getAttribute("aria-selected")) !== "true") {
      await page.keyboard.press("ArrowDown");
      await expect(chosen(page)).toHaveCount(1);
    }
    await expect(does(page)).toHaveText("Back to the standard look");
    await page.keyboard.press("Enter");
    await expect(search(page)).toHaveCount(0);
    await expect(palette).toHaveAttribute("data-palette", "charcoal");
    for (const [key, was] of Object.entries(UNREADABLE)) {
      const info: SettingInfo = SETTINGS[key as keyof typeof UNREADABLE];
      const standard = "default" in info ? info.default : null;
      expect(standard).not.toBe(was);
      await expect
        .poll(() => setting(ws, key as SettingKey), key)
        .toEqual(standard);
    }
    // And there is a way back from that.
    await page.getByRole("button", { name: "Undo" }).click();
    await expect(palette).toHaveAttribute("data-palette", "own");
  });

test("search_assistant_row: there is nobody to ask yet", async ({ ws }) => {
  await ws.talk();
  const { page } = ws;
  await openSearch(page);
  for (const words of ["payment", "zebra", "ask"]) {
    await type(page, words);
    await expect(rows(page).first()).toBeVisible();
    await expect(search(page).locator('[data-kind="assistant"]')).toHaveCount(
      0,
    );
  }
});

test("search_untrusted_text: what others wrote is text in the list and beside it", async ({
  ws,
}) => {
  const dialogs: string[] = [];
  ws.page.on("dialog", (dialog) => {
    dialogs.push(dialog.message());
    void dialog.dismiss();
  });
  const { project, margo } = await ws.talk("Payment step");
  const tag = `<img src=x onerror="alert('zebra')">`;
  const evil = `zebra \u{1b}[31mred \u{202e}gpj.exe ${tag} [a script](javascript:alert(1)) [a page](https://example.com/zebra) ![a picture](https://example.com/zebra.png)`;
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: `zebra <b>title</b>`,
  });
  const messages = await say(ws, session, evil);
  await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages[0]?.id as string,
    title: `zebra <i>thread</i>`,
  });
  await ws.call("project.update", {
    id: project,
    purpose: `zebra <u>purpose</u> \u{202e}`,
  });
  await ws.call("agent.create", {
    handle: "zebra",
    name: "<s>zebra</s>",
    persona: `${tag} \u{200b}`,
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  expect(margo).toBeTruthy();

  const { page } = ws;
  await openSearch(page);
  await type(page, "zebra");
  await expect(row(page, "zebra <b>title</b>")).not.toHaveCount(0);
  await expect(row(page, "zebra <i>thread</i>")).toHaveCount(1);
  await expect(row(page, "<s>zebra</s>")).toHaveCount(1);
  await expect(row(page, "zebra <u>purpose</u>")).toHaveCount(1);
  const all = await rows(page).count();
  for (let at = 0; at < all; at++) {
    // Each of them beside the list as well.
    await expect(beside(page).getByRole("button").last()).toBeVisible();
    const names = await search(page)
      .locator(".search-found *, .search-beside *")
      .evaluateAll((all) => [
        ...new Set(all.map(({ localName }) => localName)),
      ]);
    for (const name of ["img", "script", "iframe", "a", "b", "i", "s", "u"])
      expect(names, `row ${at}`).not.toContain(name);
    await page.keyboard.press("ArrowDown");
  }

  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(tab(page, "Messages")).toHaveAttribute("aria-pressed", "true");
  const said = row(page, "You in").first();
  await expect(said).toContainText("<img src=x");
  // What nobody can see is written out, in both places.
  await expect(said.locator(".hidden-character")).toHaveText([
    "U+001B",
    "U+202E",
  ]);
  const text = beside(page).locator(".search-said");
  await expect(text).toContainText(tag);
  await expect(text).toContainText("a script (javascript:alert(1))");
  await expect(text).toContainText("Picture, not loaded: a picture");
  // Not even a link that the chat would open. It says where it leads.
  await expect(text).toContainText("https://example.com/zebra");
  await expect(text.locator("a, button, [href], [src]")).toHaveCount(0);
  await expect(text.locator(".hidden-character")).toHaveText([
    "U+001B",
    "U+202E",
  ]);
  for (const words of ["a script", "a page", "a picture"])
    await text.getByText(words).first().click();
  await expect(search(page)).toBeVisible();
  expect(dialogs).toEqual([]);
  expect(ws.goober.app.windows()).toHaveLength(1);
});

test("search_a11y_tokens: roles, how many there are, and nothing that axe finds", async ({
  ws,
}) => {
  const { session, project } = await ws.talk("Payment step");
  await say(ws, session, "Should the payment step save cards?");
  await ws.call("session.create", {
    project_id: project,
    title: "Payment terms",
  });
  const { page } = ws;
  const status = search(page).getByRole("status");
  for (const palette of ["charcoal", "paper", "high_contrast"]) {
    await put(ws, { "look.palette": palette });
    await expect(page.locator("html")).toHaveAttribute("data-palette", palette);
    await openSearch(page);
    await expect(rows(page).first()).toBeVisible();
    expect(await violations(page), `${palette}, open`).toEqual([]);
    await type(page, "payment");
    await expect(row(page, "Payment terms")).toHaveCount(1);
    await expect(status).toHaveText(/^\d+ results\.$/);
    expect(await violations(page), `${palette}, found`).toEqual([]);
    await type(page, "dark mode");
    await expect(beside(page).getByRole("radio").first()).toBeVisible();
    expect(await violations(page), `${palette}, setting`).toEqual([]);
    await type(page, "zebra");
    await expect(status).toHaveText("No results.");
    expect(await violations(page), `${palette}, nothing`).toEqual([]);
    await page.keyboard.press("Escape");
  }

  await openSearch(page);
  await expect(field(page)).toHaveAttribute("aria-expanded", "true");
  const list = await field(page).getAttribute("aria-controls");
  await expect(search(page).getByRole("listbox")).toHaveAttribute(
    "id",
    list as string,
  );
  await type(page, "payment");
  await expect(
    search(page).getByRole("listbox").getByRole("group", { name: "Sessions" }),
  ).toBeVisible();
  await expect(field(page)).toHaveAccessibleDescription(
    /Return Open session.*tab one kind at a time/,
  );
  await page.keyboard.press("Tab");
  await expect(status).toHaveText("2 sessions.");
  // Tab leads nowhere else, so all that can be used has a key of its own.
  await expect(field(page)).toBeFocused();
});

test("search_first_words: a session without a title says how it began", async ({
  ws,
}) => {
  const { project } = await ws.talk();
  const { id: session } = await ws.call("session.create", {
    project_id: project,
  });
  await say(ws, session, "Invoice\u{202e}s for the wholesale zebra customers");
  const { page } = ws;
  await openSearch(page);
  const names = async (at: Locator) => {
    await expect(at).toContainText("s for the wholesale zebra customers");
    await expect(at).toContainText("U+202E");
    expect(await at.innerText()).not.toContain("\u{202e}");
  };
  await type(page, "wholesale");
  await expect(chosen(page)).toHaveAttribute("data-kind", "session");
  await names(chosen(page));
  await names(beside(page).getByRole("heading").first());
  // And where it is only the place of something else.
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(chosen(page)).toHaveAttribute("data-kind", "message");
  await expect(chosen(page).locator(".search-about")).toContainText(
    "s for the wholesale zebra customers",
  );
  await names(beside(page).getByRole("heading").first());
});
