// Home begins with the piece of work. Somebody new says what they are working on, and
// what is missing for an answer is asked for after that, one thing at a time. How far
// that is, is counted in firstrun.spec.ts.

import type { Locator, Page } from "@playwright/test";
import { CHANNEL } from "../src/preload/api.ts";
import type { KnownMethod } from "../src/preload/calls.ts";
import {
  PALETTES,
  type PaletteName,
} from "../src/renderer/appearance/tokens/palettes.ts";
import { Installed } from "./stand-ins.ts";
import { TOOL } from "./tools.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const WORK = "Discounted carts are sometimes a cent out";
const ASKS = "What are you working on?";
const MODELS = "Where do your agents get their models?";
const CHOSEN = {
  burst_ask: { micro_usd: 2_000_000 },
  daily_stop: { micro_usd: 10_000_000 },
};
/** It looks like one, and nobody has it. */
const KEY = ["sk", "ant", "api03", "x".repeat(40)].join("-");

const main = (page: Page) => page.getByRole("main");
const heading = (page: Page) => page.locator("main h1");
const link = (page: Page, name: string | RegExp) =>
  main(page).getByRole("link", { name });
const button = (page: Page, name: string) =>
  main(page).getByRole("button", { name, exact: true });
const box = (page: Page) => page.locator(".home-card textarea");
const projectName = (page: Page) =>
  page.getByLabel("Project name", { exact: true });
const step = (page: Page, id: string) => page.locator(`[data-step="${id}"]`);
const forWork = (page: Page) => page.locator(".for-work");
/** The agent that is only offered. */
const offered = (page: Page) => page.locator(".offered-agent");
const agents = async (ws: Workspace) => (await ws.call("agent.list", {})).items;
const sessions = async (ws: Workspace) =>
  (await ws.call("session.list", {})).items;
const isOver = async (ws: Workspace) =>
  (await ws.call("settings.get", { keys: ["onboarding.done"] }))[
    "onboarding.done"
  ];

/** What the browser does with Command and V, without the clipboard of this Mac. */
const paste = (field: Locator, text: string) =>
  field.evaluate((field, text) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", text);
    const event = { clipboardData, bubbles: true, cancelable: true };
    field.dispatchEvent(new ClipboardEvent("paste", event));
  }, text);

/** Which of the three are done, as the row says it. */
async function expectDone(page: Page, ...done: string[]): Promise<void> {
  for (const id of ["project", "model", "limits"])
    await expect(step(page, id)).toHaveAttribute(
      "data-state",
      done.includes(id) ? "done" : /next|later/,
    );
}

/** This agent is made elsewhere, just before the next call of the method. */
const meanwhile = (ws: Workspace, method: KnownMethod, agent: object) =>
  ws.goober.app.evaluate(
    ({ ipcMain }, [channel, method, agent]) => {
      type Handler = (
        event: unknown,
        method: string,
        params?: object,
      ) => unknown;
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel) as Handler;
      all.set(channel, async (event, asked, params) => {
        if (asked !== method) return real(event, asked, params);
        all.set(channel, real);
        await real(event, "agent.create", agent);
        return real(event, asked, params);
      });
    },
    [CHANNEL.invoke, method, agent] as const,
  );

/** Everything but an agent, made in another way than Home leads to it. */
async function readyToStart(ws: Workspace, folder = "shop"): Promise<string> {
  await ws.call("limits.set", CHOSEN);
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { project } = await ws.project([], { folder });
  // Whether there is a key is asked again when the user comes back.
  await ws.page.evaluate(() => window.dispatchEvent(new Event("focus")));
  return project;
}

/**
 * The next call of this method from the page goes wrong. It is `refused`, or the
 * engine does it and its answer is `lost`.
 */
const goesWrong = (
  ws: Workspace,
  method: KnownMethod,
  how: "refused" | "lost",
) =>
  ws.goober.app.evaluate(
    ({ ipcMain }, [channel, method, how]) => {
      type Handler = (
        event: unknown,
        method: string,
        params?: object,
      ) => unknown;
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel) as Handler;
      all.set(channel, async (event, asked, params) => {
        if (asked !== method) return real(event, asked, params);
        all.set(channel, real);
        if (how === "lost") await real(event, asked, params);
        const code = how === "lost" ? "connection_lost" : "internal";
        return { error: { code, message: "" } };
      });
    },
    [CHANNEL.invoke, method, how] as const,
  );

// What is asked --------------------------------------------------------------------

test("start_with_work: the first thing on Home is what the user is working on", async ({
  ws,
}) => {
  const { page } = ws;
  await expect(heading(page)).toHaveText(ASKS);
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveAttribute("placeholder", WORK);
  await expect(main(page)).toContainText(
    "Talk a change through with agents, make a plan, and send it to Claude Code or Codex. You review what it changes.",
  );
  // Nothing else asks for a choice, and what else there is comes after the box.
  const all = main(page).locator("a, button, input, select, textarea");
  await expect(all).toHaveText([
    "",
    "Plan this",
    "Open a coding tool",
    "How Goober works",
  ]);
  await expectDone(page);
  await expect(link(page, "How Goober works")).toHaveAttribute(
    "href",
    "#/guide",
  );
  await expect(page.locator(".home-picture")).toBeVisible();
  expect(await violations(page)).toEqual([]);

  // Without a word there is nothing to plan, and that is said.
  await button(page, "Plan this").click();
  const said = page.getByRole("alert");
  await expect(said).toHaveText(
    "Write what you're working on first. One sentence is enough.",
  );
  await expect(box(page)).toBeFocused();
  await expect(heading(page)).toHaveText(ASKS);
  await page.keyboard.type(WORK);
  await expect(said).toHaveCount(0);
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("New project");

  // All of that was only words.
  expect(await agents(ws)).toEqual([]);
  expect((await ws.call("channel.list", {})).items).toEqual([]);
  expect(await ws.requests()).toEqual([]);
});

test("work_kept: it is on every step, after a restart, and after going elsewhere", async ({
  ws,
}) => {
  test.slow();
  const long = `${WORK}. ${"I think that the total is rounded twice. ".repeat(6)}`;
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(box(ws.page)).toBeFocused();
  await ws.page.keyboard.type(long);
  /** On one line, however long it is. */
  const isThere = async (where: string) => {
    const line = forWork(ws.page);
    await expect(line, where).toContainText(`For: ${WORK}`);
    const { isCut, rows } = await line.evaluate((it) => ({
      isCut: it.scrollWidth > it.clientWidth,
      rows: it.getClientRects().length,
    }));
    expect({ isCut, rows }, where).toEqual({ isCut: true, rows: 1 });
  };
  const isInTheBox = async (where: string) => {
    await expect(box(ws.page), where).toHaveValue(long);
    await expect(heading(ws.page), where).toHaveText(ASKS);
  };
  await button(ws.page, "Plan this").click();
  await isThere("code");
  await link(ws.page, "Back to your message").click();
  await isInTheBox("back");
  await ws.open("settings", "about");
  await ws.open("home");
  await isInTheBox("elsewhere");
  await ws.restart();
  await isInTheBox("restart");

  // The same once a part of it is done.
  await ws.folderDialog(await checkout(ws, "shop-two"));
  await button(ws.page, "Plan this").click();
  await button(ws.page, "Add a repository").click();
  await expect(projectName(ws.page)).toHaveValue(WORK);
  await isThere("the form");
  await button(ws.page, "Create project").click();
  await expect(heading(ws.page)).toHaveText(MODELS);
  await isThere("models");
  await ws.restart();
  await ws.open("home");
  await isInTheBox("restart in between");
  await button(ws.page, "Plan this").click();
  await expect(heading(ws.page)).toHaveText(MODELS);
  await button(ws.page, "Add a key").click();
  await paste(ws.page.getByLabel("Anthropic key", { exact: true }), KEY);
  await expect(heading(ws.page)).toHaveText("Limits");
  await isThere("limits");
  await link(ws.page, "Not now").click();
  await isInTheBox("not now");
});

// What is missing ------------------------------------------------------------------

test("steps_one_at_a_time: the code, models and limits, and going back changes nothing", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(box(page)).toBeFocused();
  await page.keyboard.type(WORK);
  const plan = button(page, "Plan this");
  await plan.click();
  await expect(heading(page)).toHaveText("New project");
  await expect(main(page)).toContainText("1 of 3");
  await button(page, "Add a repository").click();
  // Who gets what they read is one sentence, and it isn't a question.
  await expect(
    page.getByRole("checkbox", { name: /^Let agents read/ }),
  ).toBeChecked();
  await expect(main(page)).toContainText(
    "What they read is sent to each agent's provider.",
  );
  await button(page, "Create project").click();

  await expect(heading(page)).toHaveText(MODELS);
  await expect(main(page)).toContainText("2 of 3");
  await link(page, "Not now").click();
  await expectDone(page, "project");
  // What was done says so, and can be changed.
  await expect(step(page, "project").locator("svg")).toBeVisible();
  await expect(link(page, "Change your code")).toBeVisible();
  await expect(link(page, /^Change (models|limits)/)).toHaveCount(0);
  await expect(heading(page)).toHaveText(ASKS);
  // There is a project to choose now, and still only one thing to do.
  await expect(
    page.locator(".home-card").locator("a, button, input, select"),
  ).toHaveText(["Plan this"]);
  expect(await violations(page)).toEqual([]);
  await plan.click();
  await expect(heading(page)).toHaveText(MODELS);
  await button(page, "Add a key").click();
  await page.keyboard.type("x");
  await page.keyboard.press("Enter");

  await expect(heading(page)).toHaveText("Limits");
  await expect(main(page)).toContainText("3 of 3");
  await link(page, "Not now").click();
  await expectDone(page, "project", "model");
  const [project] = (await ws.call("project.list", {})).items;
  await plan.click();
  await expect(heading(page)).toHaveText("Limits");
  await button(page, "Use these limits").click();
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue(WORK);
  await expectDone(page, "project", "model", "limits");
  await expect(main(page)).toContainText("That's all Goober needs.");
  await expect(plan).toHaveCount(0);
  await expect(button(page, "Start")).toBeEnabled();
  expect(await violations(page)).toEqual([]);

  // Coming back twice has made nothing twice.
  const { items } = await ws.call("project.list", {});
  expect(items).toEqual([project]);
  expect(await ws.call("limits.get", {})).toMatchObject(CHOSEN);
});

test("steps_one_at_a_time: what was done in another order counts", async ({
  ws,
}) => {
  const { page } = ws;
  await expect(box(page)).toBeFocused();
  await page.keyboard.type(WORK);
  const leadsTo = async (title: string) => {
    await button(page, "Plan this").click();
    await expect(heading(page)).toHaveText(title);
    await ws.open("home");
    await expect(heading(page)).toHaveText(ASKS);
    await expect(box(page)).toHaveValue(WORK);
  };
  await ws.call("limits.set", CHOSEN);
  await expectDone(page, "limits");
  await leadsTo("New project");
  await ws.call("secrets.set", { provider: "openai", key: "x" });
  await ws.open("settings");
  await ws.open("home");
  await expectDone(page, "model", "limits");
  await leadsTo("New project");
  await ws.project([]);
  await expectDone(page, "project", "model", "limits");
  await expect(offered(page)).toContainText("GPT-6.2 Sol");
  await expect(button(page, "Start")).toBeEnabled();
});

test("steps_one_at_a_time: what was put away is no first run", async ({
  ws,
}) => {
  const { page } = ws;
  const { channel, project } = await ws.project([]);
  await expect(heading(page)).toHaveText(ASKS);
  await ws.call("project.close", { id: project });
  await expect(heading(page)).not.toHaveText(ASKS);
  await expect(page.locator("[data-step]")).toHaveCount(0);
  await expect(page.locator("[data-need]")).toHaveAttribute(
    "data-need",
    "projects_closed",
  );
  await ws.call("channel.archive", { id: channel });
  await expect(page.locator("[data-need]")).toHaveAttribute(
    "data-need",
    "channels_archived",
  );
  await expect(heading(page)).not.toHaveText(ASKS);
});

test("project_after_work: the form is named after it, and says where it happens", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.folderDialog(await checkout(ws, "shop"));
  await expect(box(page)).toBeFocused();
  await page.keyboard.type(`${WORK}. It is the rounding, I think.`);
  await page.keyboard.press("Enter");
  await button(page, "Add a repository").click();
  await expect(projectName(page)).toHaveValue(WORK);
  await expect(projectName(page)).toHaveAccessibleDescription(
    /A project is one piece of work, with one plan\. Name it after what should come out\./,
  );
  const made = page.getByRole("complementary", {
    name: "What Goober will make",
  });
  await expect(made).toContainText(
    "Goober makes a folder and a branch for this project. Your own checkout stays as it is.",
  );
  await expect(made).toContainText(
    "goober/discounted-carts-are-sometimes-a-cent-out",
  );
  // The first channel comes with it, and is no question.
  await expect(page.getByLabel("Channel")).toHaveCount(0);
  await expect(made).toContainText("Work, a group for your projects");
  expect(await violations(page)).toEqual([]);

  // A ticket is called like the ticket, and nothing at all like the repository.
  for (const [text, name] of [
    [
      "https://linear.app/acme/issue/ABC-455/dedupe-webhook-deliveries",
      "ABC-455 Dedupe webhook deliveries",
    ],
    ["", "shop"],
    ["The refund rounds down", "The refund rounds down"],
  ] as const) {
    await ws.open("home");
    await box(page).fill(text);
    await ws.open("projects", "new-project", "any", "home");
    await expect(projectName(page)).toHaveValue(name);
  }
  // What the user types is theirs.
  await ws.open("home");
  await button(page, "Plan this").click();
  await expect(projectName(page)).toHaveValue("The refund rounds down");
  await projectName(page).fill("Refunds");
  await button(page, "Create project").click();
  await expect(heading(page)).toHaveText(MODELS);
  const [project] = (await ws.call("project.list", {})).items;
  const [channel] = (await ws.call("channel.list", {})).items;
  expect(project).toMatchObject({
    name: { text: "Refunds" },
    channel_id: channel?.id,
    agent_reading: "on",
  });
  expect(channel?.name).toEqual({ text: "Work" });

  // Somebody who comes from elsewhere is not on their way to that.
  await ws.open("projects", "new-project");
  await expect(projectName(page)).toHaveValue("shop");
  await expect(forWork(page)).toHaveCount(0);
});

test("long_work: a long sentence makes a project, and the next one has a number", async ({
  ws,
}) => {
  const { page } = ws;
  // More than a folder can be called, with the number after it.
  const name = "When a discount code is applied to a cart with three items";
  await ws.folderDialog(await checkout(ws, "shop"));
  await box(page).fill(`Hi! ${name}, the total is a cent off.\nEvery time.`);
  await button(page, "Plan this").click();
  await button(page, "Add a repository").click();
  await expect(projectName(page)).toHaveValue(name);
  await button(page, "Create project").click();
  await expect(heading(page)).toHaveText(MODELS);

  await ws.open("projects", "new-project", "any", "home");
  await expect(projectName(page)).toHaveValue(/ 2$/);
  await button(page, "Create project").click();
  await expect
    .poll(async () => (await ws.call("project.list", {})).items.length)
    .toBe(2);
});

test("key_pasted: all of a key is saved at once, and nothing else is", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.open("home", "models");
  await button(page, "Add a key").click();
  const field = page.getByLabel("Anthropic key", { exact: true });
  await expect(main(page)).toContainText(
    "A key that you paste is saved at once.",
  );
  // Only the button of what is open stands out.
  await expect(main(page).locator(".button-main")).toHaveText(["Save key"]);
  const has = async () =>
    (await ws.call("secrets.exists", { provider: "anthropic" })).exists;
  // A password, a key of somebody else, and one with something around it.
  for (const other of [
    "correct horse battery staple",
    ["sk", "proj", "x".repeat(40)].join("-"),
    `my key: ${KEY}`,
  ]) {
    await paste(field, other);
    await page.waitForTimeout(150);
    await expect(heading(page)).toHaveText(MODELS);
    expect(await has(), other).toBe(false);
  }
  // Only a paste does it. Whoever types one is not done before they say so.
  await field.fill(KEY);
  await page.waitForTimeout(150);
  expect(await has()).toBe(false);
  await field.fill("");
  await paste(field, `${KEY}\n`);
  await expect.poll(has).toBe(true);
  await expect(heading(page)).not.toHaveText(MODELS);
  expect(await ws.requests()).toEqual([]);
});

// Who answers ----------------------------------------------------------------------

test("planner_made: it is there with the press of Start, and not before", async ({
  ws,
}) => {
  const { page } = ws;
  const project = await readyToStart(ws);
  const { models } = await ws.call("models.list", { provider: "anthropic" });
  const usual = models.find(({ usual }) => usual);
  await expect(offered(page)).toContainText("Planner");
  await expect(offered(page)).toContainText(usual?.name ?? "?");
  await expect(main(page)).toContainText(
    /Planner\S? asks what's unclear and works out a plan with you\./,
  );
  await expect(button(page, "Start")).toBeVisible();
  // It is only offered, wherever that is looked at.
  await ws.open("projects", "new-session");
  await expect(offered(page)).toContainText("Planner");
  await ws.open("agents");
  await expect(main(page)).not.toContainText("Planner");
  await ws.open("home");
  await box(page).fill(WORK);
  await expect(offered(page)).toBeVisible();
  expect(await agents(ws)).toEqual([]);

  await ws.script([{ text: ["Is it every cart?"] }]);
  await page.keyboard.press("Enter");
  const session = await ws.begun();
  await ws.quiet(session);
  await expect(main(page)).toContainText("Is it every cart?");
  const [planner, ...more] = await agents(ws);
  expect(more).toEqual([]);
  expect(planner).toMatchObject({
    name: { text: "Planner" },
    handle: { text: "planner" },
    provider: "anthropic",
    model: usual?.id,
  });
  expect(await sessions(ws)).toMatchObject([
    { id: session, project_id: project, agents: [planner?.id] },
  ]);
  const { channel_id: id } = await ws.call("project.get", { id: project });
  expect((await ws.call("channel.get", { id })).agents).toEqual([planner?.id]);
  // What it was told is how to plan, and what the user wrote.
  const [request, ...others] = await ws.requests();
  expect(others).toEqual([]);
  for (const said of ["a test that fails now", "to the coding tool", WORK])
    expect(JSON.stringify(request)).toContain(said);

  // This is no first run any more.
  await ws.open("home");
  await expect(heading(page)).not.toHaveText(ASKS);
  await expect(page.locator("[data-step]")).toHaveCount(0);
  await expect(offered(page)).toHaveCount(0);
});

test("planner_made: nobody is offered where there is an agent, also an archived one", async ({
  ws,
}) => {
  const { page } = ws;
  await readyToStart(ws);
  await expect(offered(page)).toBeVisible();
  const { agent } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "anthropic",
    model: "claude-opus-5-5",
  });
  await expect(offered(page)).toHaveCount(0);
  await ws.call("agent.archive", { id: agent.id });
  await expect(page.locator("[data-need]")).toHaveAttribute(
    "data-need",
    "agents_archived",
  );
  await expect(offered(page)).toHaveCount(0);
  await box(page).fill(WORK);
  await page.keyboard.press("Enter");
  await expect(page.locator("[data-need] .button")).toBeFocused();
  expect(await agents(ws)).toHaveLength(1);
  expect(await sessions(ws)).toEqual([]);
});

test("planner_once: two fast clicks begin one session with one agent", async ({
  ws,
}) => {
  const { page } = ws;
  await readyToStart(ws);
  await box(page).fill(WORK);
  await expect(offered(page)).toBeVisible();
  await ws.script([{ text: ["Yes."] }, { text: ["Yes."] }]);
  await button(page, "Start").evaluate((it: HTMLElement) => {
    it.click();
    it.click();
  });
  await ws.quiet(await ws.begun());
  expect(await agents(ws)).toHaveLength(1);
  expect(await sessions(ws)).toHaveLength(1);
  expect(await ws.requests()).toHaveLength(1);
});

for (const [name, method, how] of [
  ["the session was refused", "session.create", "refused"],
  ["the answer about the agent was lost", "agent.create", "lost"],
  ["the agent was refused", "agent.create", "refused"],
  ["it could not join the channel", "channel.set_agents", "refused"],
] as const)
  test(`planner_once: ${name}, and the second click makes no other one`, async ({
    ws,
  }) => {
    const { page } = ws;
    await readyToStart(ws);
    await box(page).fill(WORK);
    await expect(offered(page)).toBeVisible();
    await ws.script([{ text: ["Yes."] }]);
    await goesWrong(ws, method, how);
    await button(page, "Start").click();
    // It says so, nothing has begun, and the words are still there.
    await expect(page.locator(".home-card .problem")).toBeVisible();
    await expect(box(page)).toHaveValue(WORK);
    expect(await sessions(ws)).toEqual([]);
    expect(await ws.requests()).toEqual([]);
    await button(page, "Start").click();
    const session = await ws.begun();
    await ws.quiet(session);
    const all = await agents(ws);
    expect(all).toMatchObject([{ name: { text: "Planner" } }]);
    expect(await sessions(ws)).toMatchObject([
      { id: session, agents: [all[0]?.id] },
    ]);
    expect(await ws.requests()).toHaveLength(1);
  });

// The click comes before this window has heard of them.
for (const [name, method, who] of [
  ["somebody else", "agent.list", { handle: "margo", name: "Margo" }],
  ["the same one", "agent.create", { handle: "planner", name: "Planner" }],
] as const)
  test(`planner_once: ${name} was made elsewhere in that moment, and is asked`, async ({
    ws,
  }) => {
    const { page } = ws;
    await readyToStart(ws);
    await box(page).fill(WORK);
    await expect(offered(page)).toBeVisible();
    await ws.script([{ text: ["Yes."] }]);
    const model = "claude-opus-5-5";
    await meanwhile(ws, method, { ...who, provider: "anthropic", model });
    await button(page, "Start").click();
    const session = await ws.begun();
    await ws.quiet(session);
    const all = await agents(ws);
    expect(all).toMatchObject([{ name: { text: who.name }, model }]);
    expect(await sessions(ws)).toMatchObject([
      { id: session, agents: [all[0]?.id] },
    ]);
    const [request, ...others] = await ws.requests();
    expect(request).toMatchObject({ model });
    expect(others).toEqual([]);
  });

test("planner_change: the text stays, and who was chosen there is who answers", async ({
  ws,
}) => {
  const { page } = ws;
  await readyToStart(ws);
  await box(page).fill(WORK);
  const change = link(page, /^Change \S?Planner/);
  await change.click();
  // The form has all of it, and leaving it changes nothing.
  await expect(heading(page)).toHaveText("New agent");
  const name = page.getByRole("textbox", { name: "Name", exact: true });
  await expect(name).toHaveValue("Planner");
  await expect(
    page.getByRole("textbox", { name: "Handle", exact: true }),
  ).toHaveValue("planner");
  await expect(page.getByRole("textbox", { name: /^Personality/ })).toHaveValue(
    /a test that fails now/,
  );
  await expect(
    page.getByRole("radio", { name: /^Claude Sonnet 5\.6/ }),
  ).toBeChecked();
  await link(page, "Back to your message").click();
  await expect(box(page)).toHaveValue(WORK);
  await expect(offered(page)).toContainText("Claude Sonnet 5.6");
  expect(await agents(ws)).toEqual([]);

  await change.click();
  await name.fill("Margo");
  await main(page)
    .getByRole("button", { name: /^Show all .* from Anthropic/ })
    .click();
  await page.getByRole("radio", { name: /^Claude Opus 5\.5/ }).check();
  await main(page)
    .getByRole("button", { name: /^Add .*Margo/ })
    .click();
  await expect(box(page)).toHaveValue(WORK);
  await expect(heading(page)).toHaveText(ASKS);
  await expect(offered(page)).toHaveCount(0);
  await expect(main(page)).toContainText("Margo");
  await ws.script([{ text: ["Is it every cart?"] }]);
  await button(page, "Start").click();
  const session = await ws.begun();
  await ws.quiet(session);
  const all = await agents(ws);
  expect(all).toMatchObject([
    { name: { text: "Margo" }, model: "claude-opus-5-5" },
  ]);
  expect(await sessions(ws)).toMatchObject([{ agents: [all[0]?.id] }]);
  const [request] = await ws.requests();
  expect(request).toMatchObject({ model: "claude-opus-5-5" });
});

// What it costs --------------------------------------------------------------------

test("nothing_before_limits: no model hears a word before they are chosen, and off is a choice", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.project([]);
  await ws.open("settings");
  await ws.open("home");
  await box(page).fill(WORK);
  await expectDone(page, "project", "model");
  // Neither the button nor Return gets around it, however often.
  for (const go of [
    () => page.keyboard.press("Enter"),
    () => button(page, "Plan this").click(),
  ]) {
    await go();
    await expect(heading(page)).toHaveText("Limits");
    await link(page, "Not now").click();
    await expect(box(page)).toHaveValue(WORK);
  }
  // The same on the page for a new session, which has no first look.
  await ws.open("projects", "new-session");
  await expect(box(page)).toHaveValue(WORK);
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("Limits");
  const none = { burst_ask: null, daily_stop: null };
  expect(await ws.call("limits.get", {})).toEqual(none);
  expect(await agents(ws)).toEqual([]);
  expect(await ws.requests()).toEqual([]);

  await ws.open("home");
  await button(page, "Plan this").click();
  const limits = page.getByRole("checkbox", { name: /^(Ask|Stop)/ });
  await expect(limits).toHaveCount(2);
  for (const limit of await limits.all()) await limit.uncheck();
  await button(page, "Go on without limits").click();
  await expect(button(page, "Start")).toBeEnabled();
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: "off",
    daily_stop: "off",
  });
  expect(await ws.requests()).toEqual([]);
  await ws.script([{ text: ["Is it every cart?"] }]);
  await button(page, "Start").click();
  await ws.quiet(await ws.begun());
  expect(await ws.requests()).toHaveLength(1);
});

// After it -------------------------------------------------------------------------

const NEXT = "When you know what to build, put it in the plan and hand it off.";
const next = (page: Page) => page.locator(".after-first");

/** The first session, with an answer. */
async function answered(ws: Workspace): Promise<string> {
  const { page } = ws;
  await new Installed(ws).install("claude");
  await readyToStart(ws);
  await box(page).fill(WORK);
  await expect(offered(page)).toBeVisible();
  await ws.script([{ text: ["Is it"], open: true }]);
  await button(page, "Start").click();
  const session = await ws.begun();
  await expect(main(page)).toContainText("Is it");
  // It comes with the end of the answer.
  await expect(next(page)).toHaveCount(0);
  await ws.more({ text: [" every cart?"] });
  await ws.quiet(session);
  return session;
}

test("first_answer_next: one line below it, and it goes with the second message", async ({
  ws,
}) => {
  const session = await answered(ws);
  const { page } = ws;
  await expect(next(page)).toHaveCount(1);
  await expect(next(page)).toContainText(NEXT);
  // Goober says it. So it is after what the agent has said, and no part of that.
  const said = page.locator("[data-message]");
  await expect(said.last()).toContainText("Is it every cart?");
  await expect(said.locator(".after-first")).toHaveCount(0);
  const [answer, line] = await Promise.all(
    [said.last(), next(page)].map((it) => it.boundingBox()),
  );
  expect(line?.y).toBeGreaterThanOrEqual(
    (answer?.y ?? 0) + (answer?.height ?? 0),
  );
  // They are called like the two buttons at the top, and do the same.
  const [plan, off] = [
    next(page).getByRole("link", { name: "Plan" }),
    next(page).getByRole("link", { name: "Hand off" }),
  ];
  const top = page.locator(".session-header");
  await expect(top.getByRole("link", { name: /^Plan/ })).toBeVisible();
  await expect(top.getByRole("link", { name: /^Hand off/ })).toBeVisible();
  expect(await violations(page)).toEqual([]);
  await plan.click();
  const tabs = page.locator(".tab-bar [role=tab]");
  await expect(tabs.filter({ hasText: "Plan" })).toHaveCount(1);
  await ws.open("projects", "session", session);
  await tabs.first().click();
  await off.click();
  await expect(main(page)).toContainText(`Check what ${TOOL} gets`);

  // It is still there after a restart, until the user goes on.
  await ws.restart();
  await ws.open("projects", "session", session);
  await ws.page.locator(".tab-bar [role=tab]").first().click();
  await expect(next(ws.page)).toHaveCount(1);
  expect(await isOver(ws)).toBe(false);
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Then it is the rounding."] }]);
  await ws.page
    .getByRole("textbox", { name: "Message this session" })
    .fill("Yes");
  await ws.page.keyboard.press("Enter");
  await expect(next(ws.page)).toHaveCount(0);
  await ws.quiet(session);
  await expect(main(ws.page)).toContainText("Then it is the rounding.");
  await expect.poll(() => isOver(ws)).toBe(true);
  await expect(next(ws.page)).toHaveCount(0);
});

test("first_answer_next: whoever has to ask twice for an answer sees it too", async ({
  ws,
}) => {
  const { page } = ws;
  await new Installed(ws).install("claude");
  await readyToStart(ws);
  await box(page).fill(WORK);
  await expect(offered(page)).toBeVisible();
  await ws.script([
    { error: { code: "provider_failed", status: 503 } },
    { text: ["Is it every cart?"] },
  ]);
  await button(page, "Start").click();
  const session = await ws.begun();
  await main(page)
    .getByRole("button", { name: /^Ask .* again$/ })
    .click();
  await expect(main(page)).toContainText("Is it every cart?");
  await ws.quiet(session);
  await expect(next(page)).toContainText(NEXT);
  expect(await isOver(ws)).toBe(false);
});

test("first_answer_next: whoever has read it never sees it again", async ({
  ws,
}) => {
  const session = await answered(ws);
  const { page } = ws;
  await next(page).getByRole("button", { name: "Got it" }).click();
  await expect(next(page)).toHaveCount(0);
  await expect(
    page.getByRole("textbox", { name: "Message this session" }),
  ).toBeFocused();
  await expect.poll(() => isOver(ws)).toBe(true);
  await ws.restart();
  await ws.open("projects", "session", session);
  await expect(main(ws.page)).toContainText("Is it every cart?");
  await expect(next(ws.page)).toHaveCount(0);
});

test("first_answer_next: whoever has another session has seen one", async ({
  ws,
}) => {
  const { session } = await ws.answered();
  const { page } = ws;
  await ws.open("projects", "session", session);
  await expect(main(page)).toContainText("Yes.");
  await expect(next(page)).toHaveCount(1);
  const [first] = await sessions(ws);
  await ws.call("session.create", {
    project_id: first?.project_id ?? "",
    agents: first?.agents ?? [],
  });
  await expect(next(page)).toHaveCount(0);
});

// How it looks ---------------------------------------------------------------------

test("first_run_a11y: every palette, a small window with large text, and nothing moves", async ({
  ws,
}) => {
  test.slow();
  const { page } = ws;
  await page.emulateMedia({ reducedMotion: "reduce" });
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 22 });
  await ws.call("settings.set", { key: "look.space", value: "roomy" });
  const looks = async (where: string) => {
    for (const palette of Object.keys(PALETTES) as PaletteName[]) {
      await ws.call("settings.set", { key: "look.palette", value: palette });
      await expect(page.locator("html")).toHaveAttribute(
        "data-palette",
        palette,
      );
      expect(await violations(page), `${where} ${palette}`).toEqual([]);
    }
    const wide = await page.evaluate(() => {
      const it = document.querySelector(".screen") as HTMLElement;
      return it.scrollWidth - it.clientWidth;
    });
    expect(wide, where).toBeLessThanOrEqual(0);
    expect(
      await page.evaluate(() =>
        document
          .getAnimations()
          .filter(({ playState }) => playState === "running")
          .map((it) => (it as CSSAnimation).animationName),
      ),
      where,
    ).toEqual([]);
    await expectReachable(page);
  };
  await expect(heading(page)).toHaveText(ASKS);
  // The question, the box and the button are there without scrolling.
  for (const it of [heading(page), box(page), button(page, "Plan this")])
    await expect(it).toBeInViewport({ ratio: 1 });
  await looks("the first look");
  await box(page).fill(WORK);
  await ws.project([]);
  await expectDone(page, "project");
  await looks("one of three");
  await readyToStart(ws, "other");
  await ws.open("settings");
  await ws.open("home");
  await expect(offered(page)).toBeVisible();
  await expectDone(page, "project", "model", "limits");
  await looks("all of them");
});
