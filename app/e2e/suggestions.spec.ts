// What agents suggest for the plan: under their messages and in the plan itself,
// what it takes to say yes to one, and what becomes of it when a message goes.

import type { CheckTasks, Task } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { clickAfter, holdBack } from "./held.ts";
import {
  addTask,
  allTasks,
  becomes,
  listed,
  Plan,
  suggest,
  taskText,
} from "./plan.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const COLUMN = {
  title: "Add a column for saved cards",
  details: "One text column on orders.",
  done_when: "The migration runs both ways.",
};
const PICKER = {
  title: "Let people pick a saved card",
  details:
    "Put the picker above the form, with the newest card already chosen. ".repeat(
      20,
    ),
  done_when: "Nothing past the end: LAST WORDS.",
};
const NOTES = { title: "Tell people about it" };

/** A session in which an agent has said something, in front of the user. */
async function talked(ws: Workspace) {
  const { project, session, margo, finch } = await ws.answered();
  const desk = new Desk(ws, project, session);
  await desk.show();
  return { desk, project, session, margo, finch, page: desk.page };
}

const button = (at: Locator | Page, name: string | RegExp) =>
  at.getByRole("button", { name, exact: typeof name === "string" });
/** The last message of the conversation. */
const last = (page: Page) => page.locator(".log .message").last();
const chip = (at: Locator | Page) => at.locator(".under-open");
const card = (at: Locator | Page, text: string) =>
  at.locator("[data-suggestion]", { hasText: text });

/** What waits for a yes in this project, by its titles. */
const waiting = async (ws: Workspace, project: string) =>
  (await allTasks(ws, project)).suggestions.map(taskText);
const live = async (ws: Workspace, project: string) =>
  (await allTasks(ws, project)).tasks.map(taskText);

/** An agent compares the plan with the conversation and finds these. */
async function compared(ws: Workspace, session: string, ...lines: string[]) {
  const at = { session_id: session, thread_id: null };
  const { micro_usd } = await ws.call("tasks.check.preview", at);
  await ws.script([{ text: [`TASKS:\n${lines.join("\n")}\n`] }]);
  const params: CheckTasks = { ...at, shown_micro_usd: micro_usd };
  expect(await ws.call("tasks.check", params)).toMatchObject({
    complete: true,
  });
}

test("suggestion_add_after_full: one is added only after all of it was on the page", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const text = "Keep the token and never the number.";
  await suggest(ws, { session_id: session }, text, COLUMN, PICKER);
  const message = last(page);
  await expect(chip(message)).toContainText(
    /^.?Margo.? suggests 2 tasks/, // with a mark around the name
  );
  // One line of the message, and what is on it can be read past.
  await expect(message.locator(".text")).toHaveText(text);
  await expect(message).not.toContainText("TASKS:");
  await expect(message.locator("[data-suggestion]")).toHaveCount(0);
  await expect(chip(message)).toHaveAttribute("aria-expanded", "false");
  expect((await chip(message).boundingBox())?.height).toBeLessThan(40);

  await chip(message).click();
  const short = card(message, COLUMN.title);
  await expect(short).toContainText(COLUMN.details);
  await expect(short).toContainText(COLUMN.done_when);
  await expect(button(short, "Show all of it")).toHaveCount(0);
  // This one is cut, so nobody has seen its end.
  const long = card(message, PICKER.title);
  await expect(button(long, "Add")).toBeDisabled();
  await expect(long).toContainText("Add works once you have seen all of it.");
  await expect(button(message, /all/i)).toHaveText([
    "Skip all",
    "Show all of it",
  ]);
  expect(await violations(page)).toEqual([]);

  await button(long, "Show all of it").click();
  await expect(long).toBeFocused();
  await expect(button(long, "Add")).toBeEnabled();
  const all = long.locator(".task-text").first();
  expect(
    await all.evaluate((it) => it.scrollHeight <= it.clientHeight + 1),
  ).toBe(true);
  expect(await live(ws, project)).toEqual([]);
  // The second half of a double click is for nobody.
  await button(long, "Add").dblclick();
  await expect(message.locator(".suggestion-answered")).toContainText([
    "On the list",
  ]);
  await expect.poll(() => live(ws, project)).toEqual([PICKER.title]);
  expect(await waiting(ws, project)).toEqual([COLUMN.title]);
  await expect(chip(message)).toContainText(
    "suggested 2 tasks, and 1 waits for your yes",
  );
  await button(short, "Skip").click();
  await expect.poll(() => waiting(ws, project)).toEqual([]);
  expect(await live(ws, project)).toEqual([PICKER.title]);
  await expect(chip(message)).toContainText(/suggested 2 tasks$/);
  await expect(message.locator(".suggestion-answered")).toHaveCount(2);

  // The same is in the message as it was written.
  await button(message, "The list as it was written").click();
  await expect(message.locator(".under-rest")).toContainText(
    `- ${COLUMN.title} | ${COLUMN.details} | done when: ${COLUMN.done_when}`,
  );
  await button(message, "Open the plan").click();
  await new Plan(page).shows(PICKER.title);
});

test("suggestion_add_after_full: a plan behind another tab has shown nothing", async ({
  ws,
}) => {
  const { desk, page, session } = await talked(ws);
  await page.getByRole("link", { name: /^Plan: / }).click();
  await desk.shows("Payment step, Session [Payment step plan]");
  await desk.tab("Payment step, Session").click();
  await suggest(ws, { session_id: session }, "Then this.", PICKER);
  await chip(last(page)).click();
  // Nor does going from one to the other show the end of it.
  for (const tab of ["Payment step plan", "Payment step, Session"]) {
    await expect(button(page, "Show all of it")).toBeVisible();
    await expect(button(card(page, PICKER.title), "Add")).toBeDisabled();
    await desk.tab(tab).click();
  }
  await expect(button(last(page), "Show all of it")).toBeVisible();
  await expect(button(card(page, PICKER.title), "Add")).toBeDisabled();
});

test("suggestion_not_yours: what a person writes is never a suggestion", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  await ws.script([{ text: ["Fine."] }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: `This is my list.\n\n${listed(COLUMN, NOTES)}`,
  });
  await ws.quiet(session);
  await expect(last(page)).toContainText("Fine.");
  await expect(page.locator(".log")).toContainText("TASKS:");
  await expect(page.locator(".log")).toContainText(COLUMN.title);
  await expect(page.locator(".under, .under-line, .under-coming")).toHaveCount(
    0,
  );
  expect(await waiting(ws, project)).toEqual([]);
});

test("suggestion_quiet: what arrives is a number, and takes the keyboard from nobody", async ({
  ws,
}) => {
  const { page, project, session, desk } = await talked(ws);
  const box = page.getByRole("textbox", { name: /^Message/ });
  await box.fill("I am still writ");
  const tabs = await desk.drawn();
  for (const [at, tasks] of [[COLUMN], [PICKER], [NOTES]].entries()) {
    await suggest(ws, { session_id: session }, `Number ${at}.`, ...tasks);
    await expect(last(page).locator(".under-open")).toBeVisible();
  }
  await expect(box).toBeFocused();
  await page.keyboard.type("ing");
  await expect(box).toHaveValue("I am still writing");
  expect(await desk.drawn()).toBe(tabs);
  await expect(page.locator(".to-plan-new")).toHaveAttribute("data-new", "+3");
  await expect(
    page.getByRole("link", { name: /^Plan: / }),
  ).toHaveAccessibleName(
    "Plan: No tasks in this session's plan, and 3 suggestions for you to look at",
  );
  // Three in a row are three lines, and what was said is between them.
  await expect(chip(page)).toHaveCount(3);
  for (const each of await chip(page).all()) {
    const height = (await each.boundingBox())?.height;
    expect(height).toBeLessThan(40);
  }
  // All of one message in one click, and only of that one.
  const message = last(page);
  await message.hover();
  await button(message, "Skip").click();
  await expect
    .poll(() => waiting(ws, project))
    .toEqual([COLUMN.title, PICKER.title]);
  await expect(chip(message)).toContainText("suggested 1 task");
});

test("suggestion_stays_in_view: opening the last message shows it from its top", async ({
  ws,
}) => {
  const { page, session } = await talked(ws);
  await toSize(ws, 1024, 700);
  for (const at of [1, 2, 3])
    await suggest(ws, { session_id: session }, `Number ${at}. `.repeat(60));
  await suggest(ws, { session_id: session }, "Go.", COLUMN, PICKER, NOTES);
  const line = chip(last(page));
  await expect(line).toBeInViewport({ ratio: 1 });
  await line.click();
  await expect(last(page).locator("[data-suggestion]")).toHaveCount(3);
  await expect(line).toBeInViewport({ ratio: 1 });
  await expect(card(last(page), COLUMN.title)).toBeInViewport({ ratio: 1 });
  // Closed again, the end is where it was, and the view goes along with it.
  await line.click();
  await expect(line).toBeInViewport({ ratio: 1 });
  await suggest(ws, { session_id: session }, "And this.", { title: "Go on" });
  await expect(chip(last(page))).toBeInViewport({ ratio: 1 });
});

test("suggestion_edit: with other words it is added as the user wrote it", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  await suggest(ws, { session_id: session }, "Go.", COLUMN, NOTES);
  const message = last(page);
  await chip(message).click();
  await button(card(message, COLUMN.title), "Edit").click();
  const form = message.locator("[data-form]");
  const title = form.getByRole("textbox", { name: "Title" });
  await expect(title).toBeFocused();
  await title.fill("Add two columns");
  // In the plan it is the same text, and it outlives the way there.
  await page.getByRole("link", { name: /^Plan: / }).click();
  const plan = new Plan(page);
  const there = plan.at.locator("[data-form]").first();
  const same = there.getByRole("textbox", { name: "Title" });
  await expect(same).toHaveValue("Add two columns");
  await button(there, "Save and add").click();
  await plan.shows("Add two columns");
  await expect.poll(() => waiting(ws, project)).toEqual([NOTES.title]);
  const [task] = (await allTasks(ws, project)).tasks;
  expect(task).toMatchObject({ state: "open", source: { kind: "user" } });
  // The keyboard is at the next one, and not at its button.
  await expect(card(plan.at, NOTES.title)).toBeFocused();
});

test("suggestion_in_the_plan: with who made it, and the way to the message", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  await suggest(ws, { session_id: session }, "Go.", COLUMN, NOTES);
  await page.getByRole("link", { name: /^Plan: / }).click();
  const plan = new Plan(page);
  // There is no task yet, so they are all that there is to see.
  const one = card(plan.at, COLUMN.title);
  await expect(one).toContainText(/Suggested by .?Margo.? in .?Payment step/);
  await expect(card(plan.at, NOTES.title)).toContainText(
    "No one wrote when this is done.",
  );
  await expect(button(plan.at, /add all/i)).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await button(one, "Add").click();
  await plan.shows(COLUMN.title);
  await expect(card(plan.at, NOTES.title)).toBeFocused();
  // Nothing that hasn't been read is added by going on with the same key.
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await button(plan.at, "1 suggestion waits for your yes").click();
  await expect(button(plan.at, /^Suggestions/)).toBeFocused();
  expect(await live(ws, project)).toEqual([COLUMN.title]);
  await card(plan.at, NOTES.title).getByText("See the message").click();
  await expect(last(page)).toBeFocused();
  await expect(chip(last(page))).toBeVisible();
});

test("replace_side_by_side: a change is shown beside what it changes", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const said = {
    title: "Forget a card",
    details: "A button next to each card.",
    done_when: "It is gone.",
  };
  const { id, number } = await addTask(ws, project, session, said);
  await compared(
    ws,
    session,
    `- replace #${number} | Forget a card | A button next to each card, with a question. | done when: It is gone there too.`,
  );
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(page);
  const change = plan.at.locator("[data-kind=replace]");
  await expect(change).toContainText(
    /Suggested by .?Margo.?, who compared the list with/,
  );
  await expect(change).toContainText("Title, not changed");
  const side = (name: string) =>
    change.locator(".compared-side", { hasText: name });
  await expect(side("Details now")).toContainText(said.details);
  await expect(side("Details with this change").locator("ins")).toHaveText(
    ", with a question",
  );
  await expect(side("Done when now")).toContainText("It is gone.");
  const [now, then] = [
    await side("Details now").boundingBox(),
    await side("Details with this change").boundingBox(),
  ];
  expect(now?.y).toBe(then?.y);
  expect(now?.x).toBeLessThan(then?.x as number);
  await expect(button(change, "Add")).toHaveCount(0);
  const yes = button(change, `Replace task #${number}`);
  await expect(yes).toBeEnabled();
  expect(await violations(page)).toEqual([]);

  // Somebody changes the task, and the click comes before the page has heard.
  const byHand = { ...said, task_id: id, revision: 1, details: "By hand." };
  await clickAfter(ws.goober, () => ws.call("tasks.edit", byHand), yes);
  await expect(change).toContainText(
    "This suggestion, or the task that it is about, has changed since you looked. Look at it again.",
  );
  await expect(side("Details now")).toContainText("By hand.");
  await expect(change).toContainText(
    `#${number} was changed after the agent read it. What you see is what it says now.`,
  );
  await becomes(ws, id, { revision: 2, state: "open" });
  // With that beside it, it is a yes to this.
  await yes.click();
  await expect(change).toHaveCount(0);
  await becomes(ws, id, { revision: 3 });
  const row = plan.task(said.title);
  await row.locator(".task-open").click();
  await expect(row).toContainText("with a question");
  // What the user had written is kept.
  await button(row, "What it said before").click();
  await expect(row.locator(".task-versions")).toContainText("By hand.");
});

test("suggestion_about_a_task: one that goes, and those that nothing can be done with", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const one = await addTask(ws, project, session, "One");
  const two = await addTask(ws, project, session, {
    title: "Two",
    details: "All of it.",
  });
  const three = await addTask(ws, project, session, "Three");
  await compared(
    ws,
    session,
    `- drop #${one.number} | Nobody needs it by now`,
    `- drop #${two.number} | It is in One already`,
    `- replace #${three.number} | Three again |  | done when: `,
    "- replace #99 | Ninety-nine |  | done when: ",
  );
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(page);
  const drops = card(plan.at, `Take #${one.number} off the list`);
  await expect(drops).toContainText("Nobody needs it by now");
  await expect(card(plan.at, "off the list").nth(1)).toContainText(
    "All of it.",
  );
  await expect(card(plan.at, "Ninety-nine")).toContainText(
    "The agent named task #99, which can't be changed. So this would be a new task.",
  );
  await button(drops, `Drop task #${one.number}`).click();
  await becomes(ws, one.id, { state: "dropped" });
  await plan.shows("Two", "Three");

  // The user is done with one of them, and the other one is in no plan now.
  await ws.call("tasks.mark_done", { task_id: two.id, revision: 1 });
  const over = card(plan.at, `Take #${two.number} off the list`);
  await expect(over).toContainText(
    `#${two.number} isn't to do any more, so you can only skip this.`,
  );
  await expect(button(over, /^(Drop|Edit)/)).toHaveCount(0);
  await ws.call("tasks.move", {
    task_id: three.id,
    revision: 1,
    from_session: session,
    to_session: null,
  });
  const moved = card(plan.at, `Change #${three.number}`);
  await expect(moved).toContainText(
    `#${three.number} is in another plan now, so you can only skip this.`,
  );
  await expect(moved.getByRole("button")).toHaveText(["Skip"]);
  await button(plan.at, "Skip all").click();
  await expect(plan.at.locator("[data-suggestion]")).toHaveCount(0);
  await becomes(ws, three.id, { state: "open", revision: 1 });
});

test("suggestion_inert: what an agent wrote does nothing", async ({ ws }) => {
  const { page, session } = await talked(ws);
  page.on("dialog", () => {
    throw new Error("something in a suggestion ran");
  });
  const bad = {
    title: "<img src=x onerror=alert(1)> [here](javascript:alert(1))\u{202e}!",
    details: "Go to https://example.com/a **now**, \u{202e}please",
    done_when: "<script>alert(1)</script>",
  };
  const shown = bad.title.replace("\u{202e}", "<U+202E>");
  await suggest(ws, { session_id: session }, "Go.", bad);
  const message = last(page);
  await expect(chip(message)).toContainText(shown);
  await chip(message).click();
  await expect(card(message, "onerror").locator(".task-title")).toHaveText(
    shown,
  );
  expect(await message.innerText()).not.toContain("\u{202e}");
  await button(message, "The list as it was written").click();
  await expect(card(message, "onerror")).toContainText(
    "Go to https://example.com/a **now**, <U+202E>please",
  );
  await expect(message).toContainText("<script>alert(1)</script>");
  await expect(message.locator(".under :is(img, script, a)")).toHaveCount(0);
  await page.getByRole("link", { name: /^Plan: / }).click();
  const plan = new Plan(page);
  await expect(card(plan.at, "onerror")).toContainText("<U+202E>");
  await expect(plan.at.locator("img, script, .suggestions a")).toHaveCount(0);
  expect(await plan.at.innerText()).not.toContain("\u{202e}");
});

test("tasks_compare: an agent is asked after the price, and never for another one", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const { number } = await addTask(ws, project, session, "One");
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(page);
  const ask = button(plan.at, "Compare with the conversation");
  const at = plan.at.locator(".compare");
  const sent = (await ws.requests()).length;
  await ask.click();
  await expect(at).toContainText("Nothing changes until you say so.");
  const go = button(at, /^Let .?Margo.? compare \(\$[\d.]+ at most\)$/);
  await expect(go).toBeVisible();
  await expect(go).not.toBeFocused();
  expect(await violations(page)).toEqual([]);
  await button(at, "Not now").click();
  await expect(ask).toBeFocused();
  expect(await ws.requests()).toHaveLength(sent);

  // There is more to read by the time that the user says yes to the price.
  await ask.click();
  await expect(go).toBeVisible();
  const price = await go.innerText();
  await suggest(ws, { session_id: session }, "A long story. ".repeat(4_000));
  const then = (await ws.requests()).length;
  await go.click();
  await expect(at).toContainText("so nothing was sent. This is the new price.");
  expect(await go.innerText()).not.toBe(price);
  expect(await ws.requests()).toHaveLength(then);
  await ws.script([
    { text: [`TASKS:\n- drop #${number} | Nobody needs it\n`], open: true },
  ]);
  await go.click();
  await expect(at).toContainText("is comparing the list");
  // It goes on without the page, and what came of it is there afterwards.
  await page.getByRole("tab", { name: "Payment step, Session" }).click();
  await expect(plan.at).toHaveCount(0);
  await ws.more({ text: [] });
  await page.getByRole("link", { name: /^Plan: / }).click();
  await expect(at).toContainText(/.?Margo.? has 1 suggestion for this plan\./);
  await expect(plan.at.locator("[data-kind=drop]")).toHaveCount(1);
  await plan.shows("One");
  await button(at, "Close").click();
  await expect(ask).toBeFocused();
});

test("tasks_setting_cost: a change says what it costs, and works at once", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const settings = () => ws.open("projects", "project", project, "settings");
  const box = page.getByRole("checkbox", {
    name: "Collect task suggestions from agents",
  });
  const row = page.locator("label", { has: box });
  // Before the amount is there, nobody can change it.
  const price = await holdBack(ws.goober, "project.tasks_suggest_price");
  await settings();
  await expect(row).toContainText("Looking up what a change costs.");
  await expect(box).toBeDisabled();
  await price.letThrough();
  await expect(box).toBeChecked();
  await expect(box).toBeEnabled();
  await expect(row).toContainText(
    /Changing this makes agents read their open conversations again once: about (less than )?\$[\d.]+\./,
  );
  expect(await violations(page)).toEqual([]);
  await box.click();
  await expect(box).not.toBeChecked();
  await expect
    .poll(() => ws.call("project.get", { id: project }))
    .toMatchObject({ tasks_suggest: false });

  // The same words are only words now.
  await suggest(ws, { session_id: session }, "Go.", COLUMN);
  await ws.open("projects", "session", session);
  await expect(last(page)).toContainText("TASKS:");
  await expect(last(page)).toContainText(COLUMN.title);
  await expect(page.locator(".under, .under-line, .under-coming")).toHaveCount(
    0,
  );
  expect(await waiting(ws, project)).toEqual([]);

  // It can be switched on again, and one of the agents has no price by then. Such
  // a one answers only when there is no limit.
  await ws.call("limits.set", { burst_ask: "off", daily_stop: "off" });
  const provider = "fireworks";
  const { agent } = await ws.call("agent.create", {
    handle: "wren",
    name: "Wren",
    provider,
    model: "accounts/fireworks/models/unpriced",
  });
  await ws.call("session.add_agent", {
    session_id: session,
    agent_id: agent.id,
  });
  await ws.script([{ text: ["Hello."] }], provider);
  await ws.call("session.send_message", {
    session_id: session,
    text: "@wren And you?",
  });
  await ws.quiet(session);
  await settings();
  await expect(row).toContainText(
    "What that costs is unknown, because one of the models has no price.",
  );
  await box.click();
  await expect(box).toBeChecked();
  await suggest(ws, { session_id: session }, "Go.", COLUMN);
  await expect.poll(() => waiting(ws, project)).toEqual([COLUMN.title]);
});

test("purge_says_tasks: what becomes of tasks when their message is deleted", async ({
  ws,
}) => {
  const { page, project, session } = await talked(ws);
  const dialog = page.locator("dialog");
  const ask = async (message: Locator) => {
    await message.hover();
    await button(message, "Delete this message").click();
    await expect(button(dialog, "Delete it for good")).toBeEnabled();
  };
  // Nothing came of this one, so nothing is said.
  await ask(last(page));
  await expect(dialog).not.toContainText(/\btasks?\b|suggest/i);
  await page.keyboard.press("Escape");

  await suggest(ws, { session_id: session }, "Go.", COLUMN, NOTES, PICKER);
  const message = last(page);
  await chip(message).click();
  await button(card(message, COLUMN.title), "Add").click();
  await expect.poll(() => live(ws, project)).toEqual([COLUMN.title]);
  const [task] = (await allTasks(ws, project)).tasks as [Task];
  await ask(message);
  await expect(dialog).toContainText(
    "The task that you added from it stays. You can delete that too, in the next step.",
  );
  await expect(dialog).toContainText(
    "2 suggestions in it still wait for your yes. Those are deleted too.",
  );
  expect(await violations(page)).toEqual([]);
  await button(dialog, "Delete it for good").click();
  await expect(dialog.locator("li")).toHaveText([
    "1 task, with all that it ever said",
  ]);
  await expect.poll(() => waiting(ws, project)).toEqual([]);
  expect(await live(ws, project)).toEqual([COLUMN.title]);
  await expect(page.locator(".under")).toHaveCount(0);
  await button(dialog, "Delete these too").click();
  await expect(dialog).toHaveCount(0);
  await becomes(ws, task.id, { title: "purged" });
});

test("suggestion_keys: all of it without a mouse", async ({ ws }) => {
  const { page, project, session } = await talked(ws);
  await toSize(ws, 860, 600);
  await suggest(ws, { session_id: session }, "Go.", COLUMN, NOTES, PICKER);
  const message = last(page);
  await page.getByRole("region", { name: /^What was said/ }).focus();
  await page.keyboard.press("Enter");
  await expect(message).toBeFocused();
  await expectReachable(page);
  const tabTo = async (it: Locator) => {
    for (let tries = 0; tries < 40; tries++) {
      if (await it.evaluate((it) => it === document.activeElement)) return;
      await page.keyboard.press("Tab");
    }
    await expect(it).toBeFocused();
  };
  await message.focus();
  await tabTo(chip(message));
  await page.keyboard.press("Enter");
  await tabTo(button(card(message, COLUMN.title), "Add"));
  await page.keyboard.press("Enter");
  await expect.poll(() => live(ws, project)).toEqual([COLUMN.title]);
  await expect(card(message, NOTES.title)).toBeFocused();
  await expect(page.locator(".unseen[role=status]")).toHaveText(
    "#1 is on the list.",
  );
  await tabTo(button(card(message, NOTES.title), "Skip"));
  await page.keyboard.press("Enter");
  await expect(card(message, PICKER.title)).toBeFocused();
  await tabTo(button(card(message, PICKER.title), "Show all of it"));
  await page.keyboard.press("Enter");
  await expect(card(message, PICKER.title)).toBeFocused();
  await tabTo(button(card(message, PICKER.title), "Add"));
  await page.keyboard.press("Enter");
  // None is left, so it is where they all were.
  await expect(chip(message)).toBeFocused();
  await expect
    .poll(() => live(ws, project))
    .toEqual([COLUMN.title, PICKER.title]);
});
