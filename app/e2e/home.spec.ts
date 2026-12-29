// The home screen: how a session begins, which ones are there to go on with, and
// the picture, which follows the clock and rests when nobody looks at it.

import { rename } from "node:fs/promises";
import { join } from "node:path";
import type { SettingValues } from "@goober/protocol";
import type { Page } from "@playwright/test";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const card = (page: Page) => page.locator(".home-card");
const box = (page: Page) => card(page).getByRole("textbox");
const project = (page: Page) => page.getByLabel("Project", { exact: true });
const agent = (page: Page, name: string) =>
  page
    .getByRole("group", { name: "Who takes part" })
    .getByRole("button", { name, exact: true });
const need = (page: Page) => page.locator("[data-need]");
const picture = (page: Page) => page.locator(".home-picture");
const greeting = (page: Page) => page.locator("main h1");
/** The projects with work in them. */
const work = (page: Page) =>
  page.getByRole("region", { name: "Your work" }).getByRole("listitem");
const hash = (page: Page) => page.evaluate(() => location.hash);

/** The app starts there. What a test has made since is asked for once more. */
async function openHome(ws: Workspace): Promise<void> {
  await ws.open("agents");
  await ws.open("home");
}

/** The same box on the screen that asks for a project first. */
async function openNew(ws: Workspace): Promise<void> {
  await ws.open("agents");
  await ws.open("projects", "new-session");
}

/** What waits when a reply can cost more than the user has allowed. */
const SPENDS = "Agents wait for your yes to go on";

const ON = { pressed: true } as const;

type Look = Partial<SettingValues>;
async function put(ws: Workspace, look: Look): Promise<void> {
  for (const [key, value] of Object.entries(look))
    await ws.call("settings.set", { key, value } as never);
}

const sessions = async (ws: Workspace) =>
  (await ws.call("session.list", {})).items;

// How a session begins -------------------------------------------------------------

test("new_session_flow: the project and the agents that were chosen, and one message", async ({
  ws,
}) => {
  const { margo, finch, project: checkout, session } = await ws.talk();
  const { page } = ws;
  const { channel_id } = await ws.call("project.get", { id: checkout });
  const { id: billing } = await ws.call("project.create", {
    agent_reading: false,
    channel_id,
    name: "billing",
    workspace: { kind: "folder", path: await ws.folder("billing") },
  });
  await ws.script([{ text: ["It is the tax."] }], "fireworks");

  // Whatever the user did last is filled in, and they can write at once.
  await openHome(ws);
  await expect(box(page)).toBeFocused();
  await expect(project(page)).toHaveValue(checkout);
  for (const name of ["Margo", "Finch"])
    await expect(agent(page, name)).toHaveAttribute("aria-pressed", "true");

  await project(page).selectOption(billing);
  await agent(page, "Margo").click();
  await expect(card(page)).toContainText(/Finch\S? answers\./);
  await box(page).fill("Why is the total\nwrong?");
  // None of that has made anything or asked anybody.
  expect(await sessions(ws)).toHaveLength(1);
  expect(await ws.requests()).toEqual([]);

  // Whoever presses it twice has not started two.
  await expect(box(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  const id = await ws.begun();
  expect(await ws.call("session.get", { id })).toMatchObject({
    project_id: billing,
    agents: [finch],
    lead: finch,
  });
  await ws.quiet(id);
  expect(await sessions(ws)).toHaveLength(2);
  expect(await ws.requests()).toHaveLength(1);
  await expect(page.locator("main")).toContainText("It is the tax.");

  // Its project is the first in the list, and the next one begins like it.
  await openHome(ws);
  await expect(work(page)).toHaveText([/^billing/, /^checkout/]);
  await expect(box(page)).toHaveValue("");
  await expect(project(page)).toHaveValue(billing);
  await expect(agent(page, "Margo")).toHaveAttribute("aria-pressed", "false");
  await work(page).nth(1).getByRole("link").click();
  await expect.poll(() => hash(page)).toBe(`#/projects/session/${session}`);
  await expect(page.locator("main textarea")).toBeFocused();
  expect((await ws.call("session.get", { id: session })).agents).toEqual([
    margo,
    finch,
  ]);
});

test("new_session_beside_the_tool: the first question goes into the session that the project began with", async ({
  ws,
}) => {
  const { margo, finch, project: checkout } = await ws.talk();
  const { page } = ws;
  const { channel_id } = await ws.call("project.get", { id: checkout });
  const make = async (name: string, agents?: string[]) => {
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id,
      name,
      workspace: { kind: "folder", path: await ws.folder(name) },
    });
    // As when a project is made and a tool is to open in it: nobody takes part.
    const { id: session } = await ws.call("session.create", {
      project_id: id,
      title: name,
      ...(agents && { agents }),
    });
    return { id, session };
  };
  const ask = async (id: string, text: string) => {
    await ws.script([{ text: ["It is the tax."] }]);
    await openHome(ws);
    await project(page).selectOption(id);
    await box(page).fill(text);
    await page.keyboard.press("Enter");
    await expect(page.locator("main")).toContainText("It is the tax.");
    return (await hash(page)).split("/")[3];
  };
  const billing = await make("billing", []);
  await ws.open("projects", "session", billing.session, "plan");
  expect(await ask(billing.id, "Why is the total wrong?")).toBe(
    billing.session,
  );
  await ws.quiet(billing.session);
  // Whoever was chosen has joined, and the first of them has answered.
  expect(
    (await ws.call("session.get", { id: billing.session })).agents,
  ).toEqual([margo, finch]);
  // The project has one row, because there is nothing to tell apart.
  await expect(
    page.locator(".tree-session", { hasText: "billing" }),
  ).toHaveCount(0);
  // Something was said in it, so the next question is another session.
  const next = await ask(billing.id, "And the discount?");
  expect(next).not.toBe(billing.session);
  await ws.quiet(next as string);

  // Others than those who take part in it were chosen.
  const refunds = await make("refunds");
  await openHome(ws);
  await project(page).selectOption(refunds.id);
  await agent(page, "Finch").click();
  await expect(card(page)).toContainText(/Margo\S? answers\./);
  await ws.script([{ text: ["Both ways."] }]);
  await box(page).fill("Which way?");
  await page.keyboard.press("Enter");
  await expect(page.locator("main")).toContainText("Both ways.");
  const other = (await hash(page)).split("/")[3] as string;
  expect(other).not.toBe(refunds.session);
  expect((await ws.call("session.get", { id: other })).agents).toEqual([margo]);
});

test("new_session_needs: what is missing is said, with the way to it, and the text stays", async ({
  ws,
}) => {
  test.slow();
  const { page } = ws;
  const text = "Where does the total come from?";
  await openNew(ws);
  await box(page).fill(text);
  /** Return in the box leads to the button, and so to where it can be done. */
  const leads = async (code: string, title: string | RegExp, place: string) => {
    await openNew(ws);
    await expect(need(page)).toHaveAttribute("data-need", code);
    await expect(need(page)).toContainText(title);
    await expect(box(page)).toHaveValue(text);
    await box(page).press("Enter");
    await expect(need(page).locator(".button")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(greeting(page)).toHaveText(place);
  };

  await leads("no_project", "There is no project yet.", "New project");
  const { id: channel_id } = await ws.call("channel.create", {
    name: "Growth",
    agents: [],
  });
  await leads("no_project", "There is no project yet.", "New project");
  expect(await hash(page)).toContain(channel_id);
  const { id: checkout } = await ws.call("project.create", {
    agent_reading: false,
    channel_id,
    name: "checkout",
    workspace: { kind: "folder", path: await ws.folder("shop") },
  });
  // An agent is offered as soon as there is a model for it.
  await leads(
    "no_models",
    "No agent can answer yet.",
    "Where do your agents get their models?",
  );
  const provider = "fireworks";
  const model = "accounts/fireworks/models/any";
  const { agent: finch } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider,
    model,
  });
  // One step away from the session, so Return goes there at once.
  await openNew(ws);
  await expect(need(page)).toHaveAttribute("data-need", "limits_not_set");
  await box(page).press("Enter");
  await expect(greeting(page)).toHaveText("Limits");
  await page.getByRole("button", { name: "Use these limits" }).click();
  await expect(box(page)).toHaveValue(text);
  await leads("no_key", /Finch\S? has no key/, "Models and keys");
  await expect(page.getByLabel("Fireworks key", { exact: true })).toBeFocused();
  await ws.call("secrets.set", { provider, key: "x" });
  await leads("price_unknown", /doesn't know what \S?Finch/, "Finch");
  await ws.call("price.set", { provider, model, input: 1, output: 1 });

  // What was put away comes back from the list of projects.
  await ws.call("project.close", { id: checkout });
  await leads("projects_closed", "No project is open.", "Projects");
  await ws.call("project.reopen", { id: checkout });
  await ws.call("agent.archive", { id: finch.id });
  // The list opens with the first of them, and there it can come back.
  await leads("agents_archived", "Every agent is archived.", "Finch");
  await ws.call("agent.restore", { id: finch.id });

  // A key can come from elsewhere. That is seen when the window is used again.
  await ws.call("secrets.delete", { provider });
  await openNew(ws);
  await expect(need(page)).toHaveAttribute("data-need", "no_key");
  await ws.call("secrets.set", { provider, key: "x" });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(need(page)).toHaveCount(0);

  // Nobody was asked anything in all that, and now nothing is missing.
  expect(await ws.requests()).toEqual([]);
  expect(await sessions(ws)).toEqual([]);
  await ws.script([{ text: ["From the cart."] }], provider);
  await openHome(ws);
  await expect(need(page)).toHaveCount(0);
  await expect(box(page)).toHaveValue(text);
  await card(page).getByRole("button", { name: "Start" }).click();
  await ws.quiet(await ws.begun());
  expect(await ws.requests()).toHaveLength(1);

  // The limit for today is reached by then.
  await ws.call("limits.set", { daily_stop: { micro_usd: 1 } });
  await openHome(ws);
  await box(page).fill(text);
  await leads("daily_stop", "Your limit for today", "Limits");
  expect(await ws.requests()).toHaveLength(1);
});

test("new_session_folder: a project whose folder is gone can be talked about", async ({
  ws,
}) => {
  const { project: checkout } = await ws.talk();
  const { page } = ws;
  await rename(join(ws.folders, "shop"), join(ws.folders, "away"));
  await openHome(ws);
  const line = card(page).locator("[data-workspace]");
  await expect(line).toContainText("isn't where it was. Sessions still work.");
  await expect(line.getByRole("link")).toHaveAttribute(
    "href",
    `#/projects/project/${checkout}/page`,
  );
  await ws.script([{ text: ["Yes."] }]);
  await box(page).fill("Is the cart done?");
  await box(page).press("Enter");
  await ws.quiet(await ws.begun());
  expect(await ws.requests()).toHaveLength(1);
});

test("new_session_agents: somebody has to answer, and whoever is chosen is seen", async ({
  ws,
}) => {
  await ws.talk();
  const { page } = ws;
  await openHome(ws);
  await box(page).fill("Which of you is right?");
  await expect(card(page)).toContainText(
    /Margo\S? answers\. Type @ to ask others\./,
  );
  await agent(page, "Margo").click();
  await agent(page, "Finch").click();
  await expect(card(page)).toContainText("Choose who answers you.");
  // Return leads to the agents, and the choice of one leads back.
  await box(page).press("Enter");
  await expect(agent(page, "Margo")).toBeFocused();
  await page.keyboard.press("Space");
  await expect(box(page)).toBeFocused();
  expect(await sessions(ws)).toHaveLength(1);

  // The list of whom to mention opens over the rest, and the text stays put.
  await agent(page, "Finch").click();
  const top = async () => (await box(page).boundingBox())?.y;
  const before = await top();
  await box(page).press("End");
  await box(page).pressSequentially(" @fi");
  await expect(page.getByRole("listbox")).toHaveText(/^\S?Finch\S?@finch$/);
  expect(await top()).toBe(before);
  await page.keyboard.press("Enter");
  await expect(card(page)).toContainText(/Finch\S? answers\./);

  // Of many only the usual ones are there, and whoever is chosen.
  for (const name of ["Ivy", "Juno", "Otis", "Quill", "Wren"])
    await ws.call("agent.create", {
      handle: name.toLowerCase(),
      name,
      provider: "anthropic",
      model: "claude-opus-5-5",
    });
  const all = page.getByRole("group", { name: "Who takes part" });
  const more = all.getByRole("button", { name: /^Show/ });
  await expect(more).toHaveText("Show 5 more");
  await expect(agent(page, "Otis")).toHaveCount(0);
  await more.click();
  await agent(page, "Otis").click();
  await expect(more).toHaveText("Show fewer");
  await more.click();
  await expect(all.getByRole("button", ON)).toHaveText([
    /Margo/,
    /Finch/,
    /Otis/,
  ]);
  await expect(more).toHaveText("Show 4 more");
});

test("new_session_keys: Command and N, the menu, and the button lead to the message box", async ({
  ws,
}) => {
  const { project: checkout } = await ws.talk();
  const { page } = ws;
  const choose = () =>
    ws.goober.app.evaluate(({ Menu }) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById("new-session");
      item?.click();
      return [item?.label, item?.accelerator];
    });
  await ws.open("agents");
  expect(await choose()).toEqual(["New session", "Command+N"]);
  await expect(box(page)).toBeFocused();
  // Whoever is there already stays there, with what they wrote.
  await box(page).fill("Half a ");
  const address = await hash(page);
  await agent(page, "Finch").focus();
  await choose();
  await expect(box(page)).toBeFocused();
  await agent(page, "Finch").focus();
  const button = page.locator(".top-bar").getByRole("link", {
    name: "New session",
  });
  await button.click();
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue("Half a ");
  expect(await hash(page)).toBe(address);
  // From a project it begins in that project.
  await ws.open("projects", "project", checkout, "page");
  await expect(button).toHaveCount(0);
  await choose();
  await expect(project(page)).toHaveValue(checkout);
  expect(await hash(page)).toContain(checkout);
});

// What there is to go on with ------------------------------------------------------

test("work_on_home: one that asks says so where it is, and nobody goes on with what is closed", async ({
  ws,
}) => {
  const { margo, project: checkout, session } = await ws.talk();
  const { page } = ws;
  const { project: billing } = await ws.project([margo], {
    channel: "Money",
    project: "billing",
    folder: "billing",
  });
  await openHome(ws);
  await expect(work(page)).toHaveText([/^billing/, /^checkout/]);
  await expect(page.locator("main [data-waiting]")).toHaveCount(0);
  // From here on every line has its place.
  await expect(page.locator(".home-work [aria-busy='false']")).toBeVisible();

  // Before something expensive the engine asks. No line moves away for that.
  await ws.call("limits.set", { burst_ask: { micro_usd: 1 } });
  await ws.call("session.send_message", {
    session_id: session,
    text: "And the payment step?",
  });
  await expect(work(page).nth(1)).toContainText(SPENDS);
  await expect(page.locator(".home-work [data-waiting]")).toHaveCount(1);
  await expect(work(page).nth(1).locator("[data-waiting]")).toHaveCount(1);
  await openHome(ws);
  await expect(work(page).first()).toContainText("checkout");

  await ws.call("project.close", { id: billing });
  await expect(work(page)).toHaveCount(1);
  await ws.call("project.close", { id: checkout });
  await expect(work(page)).toHaveCount(0);
});

test("session_names: one without a title is called by how it began, wherever it is shown", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { project: checkout } = await ws.project([margo]);
  const { page } = ws;
  const { id } = await ws.call("session.create", { project_id: checkout });
  const side = page.locator('[data-tour-part="nav-tree"] .tree-session');
  const trail = page.getByRole("navigation", { name: "Where you are" });
  const heading = page.locator("main h1");
  await ws.open("projects", "session", id);
  for (const place of [side, trail, heading])
    await expect(place).toContainText("Untitled session");

  // From the first message on, on the page that is open.
  const words = "Why is the cart empty after signing in?";
  await ws.script([{ text: ["It is not."] }]);
  await page.locator("main textarea").fill(words);
  await page.keyboard.press("Enter");
  await expect(side).toHaveText(words);
  await expect(trail).toContainText(words);
  await expect(heading).toHaveText(words);
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
  await ws.quiet(id);

  const [message] = (await ws.call("message.list", { session_id: id }))
    .messages;
  const said = message?.id as string;
  await ws.call("thread.fork", { session_id: id, at_message_id: said });
  await ws.open("projects", "session", id, "threads");
  // The map can have so little room that it is folded, and the way back is there.
  await expect(page.getByRole("navigation", { name: /^Where / })).toContainText(
    words,
  );
  await ws.open("projects", "project", checkout, "page");
  await expect(page.locator("main .row", { hasText: words })).toHaveCount(1);
  await ws.open("projects", "project", checkout, "settings");
  await expect(page.locator(".preview-title")).toHaveText(words);

  // It is no title, so there is none to edit. What is said about it is quoted.
  await ws.open("projects", "session", id, "settings");
  await expect(heading).toHaveText(words);
  const title = page.getByLabel("What it's about");
  await expect(title).toHaveValue("");
  await expect(title).toHaveAttribute("placeholder", words);
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.locator("dialog h2")).toHaveText(
    /^Delete everything said in "\S?Why is .+ signing in\?\S?"\?$/,
  );
  await page.keyboard.press("Escape");

  // The sidebar follows when somebody gives it a title elsewhere, or takes it.
  await openHome(ws);
  await ws.call("session.rename", { id, title: "The cart" });
  await expect(side).toContainText(["The cart"]);
  expect(await page.content()).not.toContain(words);
  await ws.call("session.rename", { id, title: "" });
  await expect(side).toContainText([words]);

  // And nothing of it is left on any screen once the message is gone.
  await ws.call("message.purge", { id: said });
  await expect(side).toContainText(["Untitled session"]);
  expect(await page.content()).not.toContain(words);
});

// The picture and the greeting -----------------------------------------------------

/** On the clock of this Mac, whichever zone it is in. The third of January. */
const at = (time: string) => new Date(`2026-01-03T${time}`);

test("banner_clock_boundaries: the picture and the greeting are of the hour in which the screen opens", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.answered();
  const [morning, afternoon] = [
    ["valley-morning", "Morning, Robin. Where should we start?"],
    ["coast-afternoon", "Hi, Robin. Ready for the next one?"],
  ] as const;
  const evening = [
    "lake-evening",
    "Evening, Robin. One more idea before you go?",
  ] as const;
  const night = [
    "valley-night",
    "Hi, Robin. What are you thinking about?",
  ] as const;
  // That night still belongs to the day before.
  const before = [
    "lake-night",
    "Late one, Robin? Let's get it out of your head.",
  ] as const;
  for (const [time, [name, words]] of [
    ["04:59:59", before],
    ["05:00:00", morning],
    ["11:59:59", morning],
    ["12:00:00", afternoon],
    ["16:59:59", afternoon],
    ["17:00:00", evening],
    ["20:59:59", evening],
    ["21:00:00", night],
  ] as const) {
    await page.clock.setFixedTime(at(time));
    await openHome(ws);
    await expect(picture(page), time).toHaveAttribute("data-picture", name);
    await expect(greeting(page), time).toHaveText(words);
  }

  // Whoever is looking at it at noon keeps the one of the morning.
  await page.clock.setFixedTime(at("11:59:59"));
  await openHome(ws);
  await page.clock.setFixedTime(at("12:00:00"));
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  // Everything is drawn again for a new name.
  await ws.call("profile.update", { name: "Kim" });
  await expect(greeting(page)).toHaveText(
    "Morning, Kim. Where should we start?",
  );
  await expect(picture(page)).toHaveAttribute("data-picture", morning[0]);
  await openHome(ws);
  await expect(picture(page)).toHaveAttribute("data-picture", afternoon[0]);
});

test("greeting_name: with the name the user goes by, and well without one", async ({
  ws,
}) => {
  const { page } = ws;
  await page.clock.setFixedTime(at("08:00:00"));
  await openNew(ws);
  await expect(greeting(page)).toHaveText("Morning. Where should we start?");
  await ws.call("profile.update", { name: "Robin Example" });
  await expect(greeting(page)).toHaveText(
    "Morning, Robin Example. Where should we start?",
  );
  await ws.call("profile.update", { call_me: "Rob" });
  await expect(greeting(page)).toHaveText(
    "Morning, Rob. Where should we start?",
  );
});

declare global {
  interface Window {
    /** What the page has going on, since `counted`. */
    motion: { timers: Map<number, number>; draws: number; frames: number };
  }
}

/** From here on the page has a clock that a test can move on and stop. */
async function counted(ws: Workspace): Promise<void> {
  // A timer that began before can't be ended after that, and would go on.
  await ws.open("agents");
  await ws.page.clock.install({ time: at("08:00:00") });
  await ws.page.evaluate(() => {
    const motion = { timers: new Map<number, number>(), draws: 0, frames: 0 };
    window.motion = motion;
    const begin = window.setInterval.bind(window) as (
      job: TimerHandler,
      wait?: number,
    ) => number;
    const end = window.clearInterval.bind(window);
    const frame = window.requestAnimationFrame.bind(window);
    window.setInterval = ((job: TimerHandler, wait = 0) => {
      const id = begin(job, wait);
      // One of half a minute keeps the times and the work new, and rests between.
      if (wait < 1000) motion.timers.set(id, wait);
      return id;
    }) as typeof window.setInterval;
    window.clearInterval = ((id: number) => {
      motion.timers.delete(id);
      end(id);
    }) as typeof window.clearInterval;
    window.requestAnimationFrame = (job) => {
      motion.frames += 1;
      return frame(job);
    };
    // Every picture begins with an empty canvas.
    const canvas = CanvasRenderingContext2D.prototype;
    const { clearRect } = canvas;
    canvas.clearRect = function (...box) {
      motion.draws += 1;
      clearRect.apply(this, box);
    };
  });
  // The screen has to come again, with what is counted.
  await openHome(ws);
  // The strip shows where the user is now, and that takes a moment to fade in.
  await expect
    .poll(() => ws.page.evaluate(() => document.getAnimations().length))
    .toBe(0);
}

/** What was drawn while so much time passed, and how many timers there are. */
async function during(page: Page, time: number) {
  const now = () =>
    page.evaluate(() => {
      const { timers, draws, frames } = window.motion;
      const animations = document.getAnimations().length;
      return { timers: timers.size, draws, frames, animations };
    });
  const before = await now();
  await page.clock.runFor(time);
  const after = await now();
  return {
    timers: after.timers,
    animations: after.animations,
    draws: after.draws - before.draws,
    frames: after.frames - before.frames,
  };
}

const RESTS = { timers: 0, animations: 0, draws: 0, frames: 0 };

async function expectMoving(page: Page): Promise<void> {
  await expect(picture(page)).toHaveAttribute("data-moves", "true");
  await expect.poll(() => during(page, 1000)).toMatchObject({ timers: 1 });
  expect((await during(page, 1000)).draws).toBeGreaterThan(10);
}

async function expectStill(page: Page, why: string): Promise<void> {
  await expect(picture(page), why).toHaveAttribute("data-moves", "false");
  await expect.poll(() => during(page, 5000), why).toEqual(RESTS);
}

test("banner_12hz: one timer draws 120 pictures in ten seconds", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.talk();
  await counted(ws);
  await expectMoving(page);
  await page.clock.pauseAt(at("09:00:00"));
  expect(await during(page, 10_000)).toEqual({
    timers: 1,
    draws: 120,
    animations: 0,
    frames: 0,
  });
});

test("banner_stops: when the window is hidden, and when another one is in front", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.talk();
  await counted(ws);
  await expectMoving(page);

  const show = (state: string) =>
    page.evaluate((state) => {
      Object.defineProperty(document, "visibilityState", {
        configurable: true,
        get: () => state,
      });
      document.dispatchEvent(new Event("visibilitychange"));
    }, state);
  await show("hidden");
  await expectStill(page, "hidden");
  await show("visible");
  await expectMoving(page);

  // What a test drives has the focus, unless it says otherwise.
  const tools = await page.context().newCDPSession(page);
  const focus = (enabled: boolean) =>
    tools.send("Emulation.setFocusEmulationEnabled", { enabled });
  await focus(false);
  expect(await page.evaluate(() => document.hasFocus())).toBe(false);
  await expectStill(page, "not focused");
  await focus(true);
  await expectMoving(page);
});

test("banner_stops: when the Mac asks for less motion, and when it is out of view", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.talk();
  // One more than there are lines for.
  const [channel] = (await ws.call("channel.list", {})).items;
  for (let made = 0; made < 8; made++)
    await ws.call("project.create", {
      agent_reading: false,
      channel_id: channel?.id as string,
      name: `Project ${made}`,
      workspace: { kind: "folder", path: await ws.folder(`folder-${made}`) },
    });
  await toSize(ws, 860, 600);
  await put(ws, { "look.size": 22, "look.space": "roomy" });
  await counted(ws);
  await expectMoving(page);

  await page.emulateMedia({ reducedMotion: "reduce" });
  await expectStill(page, "less motion");
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expectMoving(page);

  await expect(work(page)).toHaveCount(8);
  await page.getByRole("link", { name: "All 9 projects" }).focus();
  const outOfView = () =>
    page.evaluate(() => {
      const edge = (part: string, side: "top" | "bottom") =>
        document.querySelector(part)?.getBoundingClientRect()[side] ?? 0;
      return edge(".home-picture", "bottom") - edge(".screen", "top");
    });
  await expect.poll(outOfView).toBeLessThanOrEqual(0);
  await expectStill(page, "out of view");
  await box(page).focus();
  await page.locator(".screen").evaluate((screen) => {
    screen.scrollTop = 0;
  });
  await expectMoving(page);
});

test("banner_stops: when the setting is off, also after a restart", async ({
  ws,
}) => {
  await ws.talk();
  await counted(ws);
  await expectMoving(ws.page);
  await put(ws, { "look.home_animate": false });
  await expectStill(ws.page, "off");
  // It is there all the same.
  await expect(picture(ws.page).locator("canvas")).toBeVisible();
  await ws.restart();
  await counted(ws);
  await expectStill(ws.page, "off after a restart");
  await put(ws, { "look.home_animate": true });
  await expectMoving(ws.page);
  await put(ws, { "look.home_scene": "none" });
  await expect(picture(ws.page)).toHaveCount(0);
  await expect.poll(() => during(ws.page, 5000)).toEqual(RESTS);
});

// How it looks -----------------------------------------------------------------------

/** The picture goes from one side of the screen to the other, and down to its lower edge. */
const covers = (page: Page) =>
  page.evaluate(() => {
    const box = (part: string) =>
      (document.querySelector(part) as HTMLElement).getBoundingClientRect();
    const canvas = box(".home-picture canvas");
    const frame = box(".home-picture");
    // Without its scroll bar, which not every Mac shows.
    const wide = document.querySelector(".screen")?.clientWidth as number;
    return (
      canvas.left <= frame.left &&
      canvas.right >= frame.right &&
      canvas.top <= frame.top &&
      Math.abs(canvas.bottom - frame.bottom) < 1 &&
      Math.abs(frame.width - wide) < 1
    );
  });

test("home_layout: the message box is in view in every layout, and each pixel is whole", async ({
  ws,
}) => {
  test.slow();
  const { page } = ws;
  await ws.talk();
  await openHome(ws);
  await expect(picture(page).locator("canvas")).toBeVisible();
  await expect(work(page)).toHaveCount(1);
  for (const [width, height] of [
    [860, 600],
    [1200, 800],
  ] as const) {
    await toSize(ws, width, height);
    for (const [size, space] of [
      [14, "compact"],
      [18, "roomy"],
    ] as const)
      for (const strip of ["left", "right", "top", "bottom"] as const)
        for (const names of ["icons", "icons_and_names"] as const) {
          await put(ws, {
            "look.size": size,
            "look.space": space,
            "look.strip": strip,
            "look.names": names,
          });
          const what = [width, size, strip, names].join(", ");
          await expect
            .poll(
              () =>
                page.evaluate(() => {
                  const { dataset } = document.documentElement;
                  const { fontSize } = getComputedStyle(document.body);
                  const { strip, names, space } = dataset;
                  return [fontSize, space, strip, names === "names"];
                }),
              what,
            )
            .toEqual([`${size}px`, space, strip, names !== "icons"]);
          // The picture follows the frame, a moment later.
          await expect.poll(() => covers(page), what).toBe(true);
          const found = await page.evaluate(() => {
            const box = (part: string) =>
              (
                document.querySelector(part) as HTMLElement
              ).getBoundingClientRect();
            const screen = document.querySelector(".screen") as HTMLElement;
            const canvas = document.querySelector(
              ".home-picture canvas",
            ) as HTMLCanvasElement;
            const outer = box(".screen");
            const inside = (part: string) => {
              const { top, bottom } = box(part);
              return top >= outer.top && bottom <= outer.bottom;
            };
            const { width } = canvas.getBoundingClientRect();
            return {
              text: inside(".home-card textarea"),
              greeting: inside(".home-greeting"),
              start: inside(".home-card [type=submit]"),
              tooWide: screen.scrollWidth > screen.clientWidth,
              step: (width * devicePixelRatio) / canvas.width,
            };
          });
          expect(found, what).toMatchObject({
            text: true,
            greeting: true,
            start: true,
            tooWide: false,
          });
          expect(found.step, what).toBeGreaterThanOrEqual(1);
          expect(found.step - Math.round(found.step), what).toBeCloseTo(0, 3);
        }
  }
});

test("home_layout: Tab follows what is seen, also after the picture got another size", async ({
  ws,
}) => {
  await ws.talk();
  await put(ws, { "look.strip": "right" });
  await openHome(ws);
  const { page } = ws;
  await expect(page.locator("html")).toHaveAttribute("data-strip", "right");
  const place = () =>
    picture(page)
      .locator("canvas")
      .evaluate((canvas) => canvas.getAttribute("style"));
  for (const wide of [900, 1100, 1000]) {
    const before = await place();
    await toSize(ws, wide, 700);
    await expect.poll(place, `${wide}`).not.toBe(before);
    await expect.poll(() => covers(page), `${wide}`).toBe(true);
    await page.locator(".top-bar").getByRole("link").last().focus();
    await page.keyboard.press("Tab");
    await expect(page.locator(".sidebar :focus"), `${wide}`).toHaveCount(1);
  }
});

for (const palette of ["paper", "high_contrast"] as const)
  test(`home_a11y: the greeting names the box, and nothing is wrong in ${palette}`, async ({
    ws,
  }) => {
    test.slow();
    const { page } = ws;
    const { session } = await ws.talk();
    await put(ws, { "look.palette": palette });
    await page.clock.setFixedTime(at("08:00:00"));
    await openHome(ws);
    await expect(work(page)).toHaveCount(1);
    await expect(
      page.getByRole("textbox", {
        name: "Morning, Robin. Where should we start?",
      }),
    ).toBeFocused();
    await expect(picture(page)).toHaveAttribute("aria-hidden", "true");
    expect(await violations(page), "at rest").toEqual([]);
    await expectReachable(page);

    // With something missing, and a question that waits.
    await ws.call("limits.set", { burst_ask: { micro_usd: 1 } });
    await ws.call("session.send_message", {
      session_id: session,
      text: "And then?",
    });
    await expect(work(page)).toContainText(SPENDS);
    await ws.call("secrets.delete", { provider: "anthropic" });
    await openHome(ws);
    await expect(need(page)).toBeVisible();
    expect(await violations(page), "with a notice").toEqual([]);
    await expectReachable(page);
  });

// The settings -----------------------------------------------------------------------

test("home_picture: a scene, another one each day or none, and the way back", async ({
  ws,
}) => {
  await ws.answered();
  const { page } = ws;
  await page.clock.setFixedTime(at("08:00:00"));
  const KEYS = ["look.home_scene", "look.home_animate"] as const;
  // A choice shows before it is stored.
  const stored = async () =>
    Object.values(await ws.call("settings.get", { keys: [...KEYS] } as never));
  const animate = page.getByLabel("Animate the home picture");
  const choose = async (name: string, shows: string | undefined) => {
    await ws.open("settings", "appearance");
    await page.getByRole("radio", { name }).check();
    await openHome(ws);
    if (shows === undefined) await expect(picture(page)).toHaveCount(0);
    else await expect(picture(page)).toHaveAttribute("data-picture", shows);
  };
  await choose("Coast", "coast-morning");
  await choose("Lake", "lake-morning");
  await choose("A new one each day", "valley-morning");
  await ws.open("settings", "appearance");
  await animate.uncheck();
  await expect(animate).toBeEnabled();
  await choose("No picture", undefined);
  // The box is still the first thing there.
  await expect(box(page)).toBeFocused();
  await ws.open("settings", "appearance");
  await expect(animate).toBeDisabled();
  await expect(page.getByText("There is no picture to animate.")).toBeVisible();
  await expect
    .poll(async () => new Set(await stored()))
    .toEqual(new Set(["none", false]));

  await page.getByRole("button", { name: "Back to the standard look" }).click();
  await expect(
    page.getByRole("radio", { name: "A new one each day" }),
  ).toBeChecked();
  await expect(animate).toBeChecked();
  await expect
    .poll(async () => new Set(await stored()))
    .toEqual(new Set(["rotate", true]));
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(page.getByRole("radio", { name: "No picture" })).toBeChecked();
  await expect(animate).not.toBeChecked();
  await expect
    .poll(async () => new Set(await stored()))
    .toEqual(new Set(["none", false]));

  await ws.restart();
  await openHome(ws);
  await expect(box(ws.page)).toBeFocused();
  await expect(picture(ws.page)).toHaveCount(0);
});
