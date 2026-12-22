// How full each agent is: in the header of a session and of a thread, and what
// the number is made of. That it is not asked for too often is in long.spec.ts,
// and that it is true in the tests of the engine.

import type { Locator, Page } from "@playwright/test";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** It can read 200,000 tokens. */
const SMALL = "claude-haiku-4-5";

const header = (page: Page) => page.locator(".session-header");
const threadHeader = (page: Page) => page.locator(".thread-header");
const meter = (where: Locator, name: string) =>
  where.locator("button.context-chip").filter({ hasText: name });
const number = (where: Locator, name: string) =>
  meter(where, name).locator(".context-number");
const details = (page: Page) => page.locator(".context-details:popover-open");
const bar = (page: Page) => page.locator('[data-bar="nearly-full"]');

async function put(ws: Workspace, look: object): Promise<void> {
  for (const [key, value] of Object.entries(look))
    await ws.call("settings.set", { key, value } as never);
}

/** An exchange with Margo, for which the provider counts this many tokens. */
async function exchange(
  ws: Workspace,
  session_id: string,
  input: number,
  thread_id?: string,
): Promise<string> {
  const usage = { input, output: 20, cache_read: 0, cache_write: 0 };
  await ws.script([{ text: ["It works."], usage }]);
  const line = thread_id ? { session_id, thread_id } : { session_id };
  // Never the same twice: no provider has two counts for one text.
  const text = `@margo and at ${input}?`;
  await ws.call("session.send_message", { ...line, text });
  const { messages } = await ws.quiet(session_id, thread_id);
  return messages.at(-1)?.id as string;
}

/** Margo on a small model, who has replied once. */
async function small(ws: Workspace, input: number) {
  const made = await ws.talk();
  await ws.call("agent.update", { id: made.margo, model: SMALL });
  const reply = await exchange(ws, made.session, input);
  return { ...made, reply };
}

test("meter_ui: a small meter for each agent, and what it is made of", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, reply } = await small(ws, 124_000);
  await ws.open("projects", "session", session);
  await expect(meter(header(page), "")).toHaveCount(2);
  await expect(number(header(page), "Margo")).toHaveText("62%");
  await expect(meter(header(page), "Margo")).toHaveAttribute(
    "data-level",
    "calm",
  );
  await expect(bar(page)).toHaveCount(0);

  await meter(header(page), "Margo").click();
  await expect(details(page)).toContainText("62% of what it can read");
  await expect(details(page).locator("dl > div")).toHaveText([
    /^Instructions and persona[\d,]+$/,
    /^About you[\d,]+$/,
    /^The conversation[\d,]+$/,
    /^What came back from threads0$/,
    /^Tasks, and how to suggest them[\d,]+$/,
    "In all, counted124,000 of 200,000",
  ]);
  await expect(details(page)).toContainText(SMALL);
  await expect(details(page)).toContainText("can take 200,000 at once");
  await expect(details(page)).toContainText(/Anthropic counted this for/);
  await expect(details(page).getByRole("link")).toHaveCount(0);

  // It stays open and says what is true now.
  await exchange(ws, session, 172_000);
  await expect(details(page)).toContainText("86% of what it can read");
  await expect(details(page)).toContainText("Nearly full");
  await expect(details(page)).toContainText(
    "A new session answers better and costs less.",
  );
  await page.keyboard.press("Escape");
  await expect(number(header(page), "Margo")).toHaveText("86%");
  await expect(meter(header(page), "Margo")).toHaveAttribute(
    "data-level",
    "nearly",
  );
  // The bar over the field is where it was, and has the same number.
  await expect(bar(page)).toHaveText(
    /^This conversation takes up 86% of what .*Margo.* can read\. A new session answers better and costs less\.New session$/,
  );

  // A thread is another conversation, and has numbers of its own.
  const { id: thread } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: reply,
    title: "Older phones",
  });
  await exchange(ws, session, 20_000, thread);
  await ws.open("projects", "session", session, "thread", thread);
  await expect(meter(threadHeader(page), "")).toHaveCount(2);
  await expect(number(threadHeader(page), "Margo")).toHaveText("10%");
  await expect(number(header(page), "Margo")).toHaveText("86%");
  await meter(threadHeader(page), "Margo").click();
  await expect(details(page)).toContainText("for each reply in this thread");
  await expect(details(page)).toContainText("20,000 of 200,000");
  // Another one takes its place.
  await meter(header(page), "Margo").click();
  await expect(details(page)).toHaveCount(1);
  await expect(details(page)).toContainText("172,000 of 200,000");
  await details(page).getByRole("link", { name: "New session" }).click();
  await expect
    .poll(() => page.evaluate(() => location.hash))
    .toBe(`#/projects/new-session/${project}`);

  // One that is over takes no more replies.
  await ws.call("thread.discard", { id: thread });
  await ws.open("projects", "session", session, "thread", thread);
  await expect(threadHeader(page)).toBeVisible();
  await expect(meter(threadHeader(page), "")).toHaveCount(0);
});

test("context_updates_ui: with a message, an agent who joins, and another model", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, margo, project } = await small(ws, 124_000);
  await ws.open("projects", "session", session);
  await expect(number(header(page), "Margo")).toHaveText("62%");
  const provider = "openai";
  const { agent } = await ws.call("agent.create", {
    handle: "ivy",
    name: "Ivy",
    provider,
    model: "gpt-6.1-sol",
  });
  await ws.call("session.add_agent", {
    session_id: session,
    agent_id: agent.id,
  });
  await expect(number(header(page), "Ivy")).toHaveText("<1%");
  await exchange(ws, session, 150_000);
  await expect(number(header(page), "Margo")).toHaveText("75%");

  // The count was for another model, so it is not one for this.
  await ws.call("agent.update", { id: margo, model: "claude-opus-5-5" });
  await expect(number(header(page), "Margo")).toHaveText("<1%");
  await meter(header(page), "Margo").click();
  await expect(details(page)).toContainText("In all, estimated");
  await expect(details(page)).toContainText("has changed since its last reply");
  await page.keyboard.press("Escape");

  // More than it can read. The number says no more than that it is full.
  await ws.call("agent.update", { id: margo, model: SMALL });
  await exchange(ws, session, 199_999);
  await ws.call("session.send_message", {
    session_id: session,
    text: `@margo ${"And one more thing. ".repeat(100)}`,
  });
  await ws.quiet(session);
  await expect(number(header(page), "Margo")).toHaveText("100%");
  await meter(header(page), "Margo").click();
  await expect(details(page)).toContainText("more to read than it can");
  await expect(details(page)).toContainText("can't answer here any more");
  await page.keyboard.press("Escape");

  // Who is gone reads nothing more, and an old session suggests no new one.
  await ws.call("agent.archive", { id: agent.id });
  await expect(header(page).getByText("archived")).toBeVisible();
  await expect(meter(header(page), "Ivy")).toHaveCount(0);
  await ws.call("project.close", { id: project });
  await expect(header(page).getByRole("button", { name: /Add/ })).toHaveCount(
    0,
  );
  await meter(header(page), "Margo").click();
  await expect(details(page).getByRole("link")).toHaveCount(0);
});

test("context_narrow_ui: the one who is nearly full is not the one cut off", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, finch } = await small(ws, 124_000);
  // With every number there would be a row for each of them.
  await ws.call("agent.update", { id: finch, name: "Finch Atwater" });
  const { agent } = await ws.call("agent.create", {
    handle: "ivy",
    name: "Ivy",
    provider: "anthropic",
    model: SMALL,
  });
  await ws.call("session.add_agent", {
    session_id: session,
    agent_id: agent.id,
  });
  const usage = { input: 172_000, output: 20, cache_read: 0, cache_write: 0 };
  await ws.script([{ text: ["Fine by me."], usage }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "@ivy and you?",
  });
  const { messages } = await ws.quiet(session);
  // The button for the threads takes some of the room.
  await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id as string,
  });
  await toSize(ws, 860, 600);
  await ws.open("projects", "session", session);
  await expect(meter(header(page), "")).toHaveCount(3);
  await expect(number(header(page), "Ivy")).toHaveText("86%");
  for (const name of ["Margo", "Finch", "Ivy"])
    await expect(meter(header(page), name)).toBeInViewport({ ratio: 1 });
  await expect(number(header(page), "Ivy")).toBeInViewport({ ratio: 1 });
  await expect(
    header(page).getByRole("button", {
      name: /Margo.*62% of what it can read/,
    }),
  ).toBeVisible();
  const width = (name: string) =>
    number(header(page), name).evaluate((it) => it.clientWidth);
  expect(await width("Margo")).toBeLessThan(2);

  // There is room again, and all of them have it back.
  await toSize(ws, 1440, 900);
  await expect.poll(() => width("Margo")).toBeGreaterThan(10);
});

test("context_window_unknown_ui: tokens, and no percentage anywhere", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await ws.talk();
  await ws.open("projects", "session", session);
  await expect(number(header(page), "Finch")).toHaveText(/^\d+ tokens$/);
  await expect(
    meter(header(page), "Finch").locator(".context-bar"),
  ).toHaveCount(0);
  await meter(header(page), "Finch").click();
  await expect(details(page)).toContainText(/about \d+ tokens to read/);
  await expect(details(page)).toContainText(
    /doesn't know how much its model, any, can read at once/,
  );
  await expect(details(page)).toContainText(/In all, estimated[\d,]+/);
  await expect(details(page)).not.toContainText("%");
  await expect(details(page).locator(".context-bar")).toHaveCount(0);
});

test("meter_none_for_coding_runs: a shell, a program and a project for a coding tool have none", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await ws.talk();
  await ws.call("project.update", { id: project, coding_tool: "opencode" });
  await ws.open("projects", "session", session);
  await expect(meter(page.locator("body"), "")).toHaveCount(2);
  await ws.open("projects", "project", project);
  await expect(page.locator(".context-chip")).toHaveCount(0);
  await page.evaluate(() => {
    location.hash = "#/terminals";
  });
  await page.locator(".tab-open").click();
  await expect(page.locator(".terminal-pane:visible")).toHaveCount(1);
  const spawned = await page.evaluate(() =>
    window.goober.invoke("terminal.spawn", {
      argv: ["/bin/sh", "-c", "exec cat"],
      cols: 80,
      rows: 24,
    }),
  );
  expect(spawned).not.toHaveProperty("error");
  await expect(page.getByRole("tab")).toHaveCount(2);
  await page.getByRole("tab").last().click();
  await expect(page.locator(".terminal-pane:visible")).toHaveCount(1);
  await expect(page.locator(".context-chip")).toHaveCount(0);
});

test("meter_a11y_tokens: by keyboard, for a screen reader, and in every look", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, margo } = await small(ws, 172_000);
  await ws.open("projects", "session", session);
  const chip = meter(header(page), "Margo");
  await expect(chip).toHaveAccessibleName(
    /^\W*Margo\W*, ?86% of what it can read, nearly full\. Show details$/,
  );
  await expect(chip).toHaveAttribute("aria-expanded", "false");
  await expectReachable(page);

  await chip.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: /86% of what it can read/ });
  await expect(dialog).toBeFocused();
  await expect(chip).toHaveAttribute("aria-expanded", "true");
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("link", { name: "New session" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(details(page)).toHaveCount(0);
  await expect(chip).toBeFocused();
  // Going on takes it away, because it would cover what comes next.
  await page.keyboard.press("Enter");
  await expect(dialog).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(meter(header(page), "Finch")).toBeFocused();
  await expect(details(page)).toHaveCount(0);

  // As many as fit into a session, with names that are too long.
  for (let at = 0; at < 14; at++) {
    const { agent } = await ws.call("agent.create", {
      handle: `agent-${at}`,
      name: `Number ${at} from the department of very long names`,
      provider: "anthropic",
      model: SMALL,
    });
    await ws.call("session.add_agent", {
      session_id: session,
      agent_id: agent.id,
    });
  }
  const { id: thread } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: (await ws.quiet(session)).messages.at(-1)?.id as string,
  });
  await expect(meter(header(page), "")).toHaveCount(16);
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const [width, height] of [
    [1440, 900],
    [860, 600],
  ] as const) {
    await toSize(ws, width, height);
    for (const look of [
      { "look.size": 14, "look.space": "compact", "look.palette": "charcoal" },
      { "look.size": 18, "look.space": "roomy", "look.palette": "paper" },
      { "look.palette": "high_contrast" },
    ]) {
      await put(ws, look);
      for (const place of [[], ["thread", thread]]) {
        await ws.open("projects", "session", session, ...place);
        const who = place.length === 0 ? header(page) : threadHeader(page);
        await expect(meter(who, "")).toHaveCount(16);
        await expectInPlace(page, who, height);
        // The last one can be got to, and what it opens is in the window.
        const last = meter(who, "Number 13");
        await last.focus();
        await expect(last).toBeInViewport({ ratio: 0.9 });
        await page.keyboard.press("Enter");
        await expect(details(page)).toBeInViewport({ ratio: 1 });
        expect(await violations(page)).toEqual([]);
        const moving = () => document.getAnimations().length;
        expect(await page.evaluate(moving)).toBe(0);
        await page.keyboard.press("Escape");
      }
    }
  }
  await ws.call("agent.archive", { id: margo });
});

/** The list takes a part of the room at most, and nothing is wider than it. */
async function expectInPlace(
  page: Page,
  who: Locator,
  height: number,
): Promise<void> {
  const list = who.locator(".session-who");
  const box = await list.boundingBox();
  expect(box?.height).toBeLessThan(height / 5);
  expect(
    await list.evaluate((list) => list.scrollWidth - list.clientWidth),
  ).toBeLessThanOrEqual(0);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    ),
  ).toBeLessThanOrEqual(0);
}
