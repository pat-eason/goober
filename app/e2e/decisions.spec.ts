// The questions that agents ask and the user decides: right below the message that
// asks, and in the plan of the session. Nothing is decided by accident, nothing of
// a question is left out, and what is decided can be found and changed. With
// stand-ins for the providers.

import type { Decision } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import {
  askDecision,
  come,
  goesOnIn,
  goHome,
  itemOn,
  linesOn,
  talkAway,
  toastOn,
} from "./waiting.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const FOUND = ["- A table", "- A queue | by @finch"];
const TAKES = "take: 2 | because: a queue retries by itself";

/** Wherever it stands: a card, or one line of it. */
const cardOf = (at: Page | Locator, question: string) =>
  at.locator("[data-decision]").filter({ hasText: question });
const messages = (page: Page) => page.locator(".message");
const rows = (page: Page) => page.locator(".decision-list > li");
const rowOf = (page: Page, question: string) =>
  rows(page).filter({ hasText: question });

/** A button that has been looked at for long enough to count. */
async function press(at: Locator, name: string | RegExp): Promise<void> {
  const button = at.getByRole("button", { name });
  if ((await button.getAttribute("data-answer")) !== null)
    await expect(button).toHaveAttribute("data-ready", "true");
  await button.click();
}

const decisionOf = (ws: Workspace, id: string): Promise<Decision> =>
  ws.call("decisions.get", { id });
/** Until the engine says so of this one. */
const becomes = (ws: Workspace, id: string, is: Record<string, unknown>) =>
  expect.poll(() => decisionOf(ws, id)).toMatchObject(is);

async function asked(
  ws: Workspace,
  question: string,
  lines?: string[],
): Promise<{ session: string; project: string; margo: string; id: string }> {
  const { session, project, margo } = await talkAway(ws);
  const item = await askDecision(ws, session, question, lines);
  const id = item.about.decision_id as string;
  return { session, project, margo, id };
}

const openPlan = (ws: Workspace, session: string) =>
  ws.open("projects", "session", session, "plan");

test("decision_in_chat: the question is answered right where it was asked", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, id } = await asked(ws, "Where do failures go?", [
    ...FOUND,
    TAKES,
  ]);
  await ws.open("projects", "session", session);
  const card = cardOf(page, "Where do failures go?");
  await expect(card).toContainText(/Margo.? asks you to decide/);
  // What the agent wrote for Goober to read is nowhere.
  await expect(page.locator("main")).not.toContainText("DECISION:");
  await expect(page.locator("main")).not.toContainText("take: 2");
  // Whose the answers are, and what the agent thinks, after all of them.
  await expect(card).toContainText(/Margo says it is .Finch.'s idea/);
  await expect(card).toContainText(/A queue[\s\S]*would take answer 2/);
  // No answer looks better, and none has the keyboard.
  await expect(card.locator("[data-answer].button-main")).toHaveCount(0);
  await expect(card.locator(":focus")).toHaveCount(0);
  // Every way out is there.
  for (const name of ["Write your own answer", "Drop it", /^Later/])
    await expect(card.getByRole("button", { name })).toBeVisible();
  await expect(page.locator("main")).not.toContainText("#1");
  expect(await violations(page)).toEqual([]);

  const before = (await ws.requests()).length;
  await goesOnIn(card).uncheck();
  await press(card, "Choose answer 1");
  await becomes(ws, id, { state: "decided", decided: { position: 1 } });
  await expect(card).toContainText("You decided: Where do failures go?");
  await expect(card).toContainText("A table");
  // It is one line now, which has the keyboard that the button had.
  await expect(card).toBeFocused();
  await expect(card.locator("[data-answer]")).toHaveCount(0);
  // The agents are told, and none of them was asked to reply.
  // That is one line, because the answer is right above it.
  const told = messages(page).last();
  await expect(told).toHaveAccessibleName(/^Goober/);
  await expect(told).toContainText("told the agents your answer");
  await expect(told).not.toContainText("A table");
  await ws.quiet(session);
  expect(await ws.requests()).toHaveLength(before);

  // The user finds that nothing happens, and has it go on from there.
  await ws.script([{ text: ["A table it is."] }]);
  const later = told.getByRole("button", { name: /^Let .*go on/ });
  await expect(told).toContainText(/The reply costs \$[\d.]+ at most/);
  await later.click();
  await expect(messages(page).last()).toContainText("A table it is.");
  await expect(messages(page).nth(-2)).toContainText(
    /asked .*Margo.* to go on with your answer/,
  );
  await expect(page.getByRole("button", { name: /^Let .*go on/ })).toHaveCount(
    0,
  );
  await ws.quiet(session);
  expect(await ws.requests()).toHaveLength(before + 1);
});

test("decision_not_from_you: a text that only looks like a question stays a text", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await ws.script([{ text: ["Fine."] }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "DECISION: Mine?\n- Yes\n- No",
  });
  await ws.quiet(session);
  await ws.open("projects", "session", session);
  await expect(messages(page).last()).toContainText("Fine.");
  await expect(page.locator("main")).toContainText("DECISION: Mine?");
  await expect(page.locator("[data-decision]")).toHaveCount(0);
});

test("decision_own_answer: with your own words, and other ones later", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, id } = await asked(ws, "Which color?");
  await ws.open("projects", "session", session);
  // Goober's line about the answer comes after the message that asked.
  const card = cardOf(page, "Which color?");
  await press(card, "Write your own answer");
  await expect(card.getByRole("textbox")).toBeFocused();
  await page.keyboard.type("None at all");
  // What is written there is kept while the user looks at something else.
  await goHome(ws);
  await ws.open("projects", "session", session);
  await expect(card.getByRole("textbox")).toHaveValue("None at all");
  await card.getByRole("button", { name: "Choose this answer" }).click();
  await expect(card).toContainText("None at all");
  await becomes(ws, id, { state: "decided", decided: { position: 3 } });

  await press(card, "Change");
  await expect(card).toContainText("Your answer");
  await press(card, "Choose answer 2 instead");
  await becomes(ws, id, { decided: { position: 2 } });
  await expect(card).toContainText("Blue");
  await expect(card).not.toContainText("None at all");
  // What the agents were told first is nowhere else now, so it is said again.
  await expect(page.locator(".decision-notice").first()).toContainText(
    "None at all",
  );
  await expect(page.locator(".decision-notice").last()).toContainText(
    "You changed your answer",
  );
});

test("decision_go_on: the agent goes on unless you say otherwise, and no key does that", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, id } = await asked(ws, "Which color?");
  await ws.open("projects", "session", session);
  const card = cardOf(page, "Which color?");
  const goesOn = goesOnIn(card);
  await expect(goesOn).toBeChecked();
  await expect(card).toContainText(/The number keys are off while .*Margo/);
  await expect(card).toContainText(/The reply costs \$[\d.]+ at most/);
  // The line that says so must not move what is to be read by that.
  await goesOn.uncheck();
  await card.focus();
  await expect(card).toContainText("Press 1 or 2 to choose.");
  const place = () =>
    card.evaluate((it) => JSON.stringify(it.getBoundingClientRect()));
  const ready = await place();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(card).toContainText("work once all of this was in view");
  expect(await place()).toBe(ready);
  await expect(card).toContainText("Press 1 or 2 to choose.");
  await goesOn.check();
  await expect(card).not.toContainText("Press 1 or 2 to choose.");
  await card.focus();
  await page.keyboard.press("1");
  expect((await decisionOf(ws, id)).state).toBe("open");
  // It isn't only that it was too early for one.
  await expect(card).not.toContainText("too soon");

  await ws.script([{ text: ["Red it is."] }]);
  await press(card, "Choose answer 1");
  await becomes(ws, id, { decided: { position: 1 } });
  await expect(messages(page).last()).toContainText("Red it is.");
  await expect(messages(page).nth(-2)).toContainText(
    /asked .*Margo.* to go on with your answer/,
  );

  // Whoever changes their mind has it go on with that.
  await press(card, "Change");
  await expect(goesOn).toBeChecked();
  await ws.script([{ text: ["Blue then."] }]);
  await press(card, "Choose answer 2 instead");
  await becomes(ws, id, { decided: { position: 2 } });
  await expect(messages(page).last()).toContainText("Blue then.");
});

test("decision_stale: what changed while you looked at it is shown, and not answered", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, id } = await asked(ws, "Which color?");
  await openPlan(ws, session);
  await press(rowOf(page, "Which color?"), "Answer now");
  const card = cardOf(page, "Which color");
  await expect(card.locator("[data-answer]").first()).toHaveAttribute(
    "data-ready",
    "true",
  );
  // The answer is on its way when the other one is there already.
  await ws.call("decisions.edit", {
    decision_id: id,
    revision: 1,
    question: "Which color for the button?",
    answers: ["Black", "White"],
  });
  await expect(card).toContainText("Which color for the button?");
  await expect(card).toContainText("This has changed since you opened it.");
  expect(await decisionOf(ws, id)).toMatchObject({ state: "open" });

  // Another client was faster with an answer. This one gets to see it.
  await ws.call("decisions.answer", {
    decision_id: id,
    revision: 2,
    position: 2,
  });
  await expect(rowOf(page, "Which color")).toContainText("White");
  await expect(page.locator("[data-answer]")).toHaveCount(0);
});

test("decision_untrusted: what an agent writes is a text and nothing else", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await asked(ws, "**Which** <b>one</b>?", [
    "- [Click](javascript:alert(1))",
    "- Pay\u202e now",
    "take: 1 | because: <img src=x onerror=alert(1)> \u001b[31mred",
  ]);
  for (const show of [
    () => ws.open("projects", "session", session),
    async () => {
      await openPlan(ws, session);
      await press(rowOf(page, "Which"), "Answer now");
    },
  ]) {
    await show();
    const card = cardOf(page, "**Which** <b>one</b>?");
    await expect(card).toContainText("[Click](javascript:alert(1))");
    await expect(card).toContainText("<img src=x onerror=alert(1)>");
    await expect(card.locator("a, img, b, strong")).toHaveCount(0);
    // What nobody could see otherwise is written out.
    await expect(card).toContainText("Pay<U+202E> now");
  }
});

test("decision_no_room: a question that nobody can answer there is still to read", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await asked(ws, "Which color?");
  await askDecision(ws, session, "Which size?");
  // Two of one agent can be open. This one has to wait, and so does the user.
  await ws.script([
    { text: ["Then:\n\nDECISION: Which shape?\n- Round\n- Square\n"] },
    { text: ["Or:\n\nDECISION: Which end?\n- Left\n- Right\ntake: 1\n"] },
  ]);
  for (const [text, question, answer] of [
    ["And?", "Which shape?", "Square"],
    ["Well?", "Which end?", "Right"],
  ] as const) {
    await ws.call("session.send_message", { session_id: session, text });
    await ws.quiet(session);
    await ws.open("projects", "session", session);
    const last = messages(page).last();
    await expect(last).toContainText(question);
    await expect(last.getByRole("listitem")).toContainText(["", answer]);
    await expect(last).not.toContainText("DECISION:");
    await expect(last).toContainText("You can answer it in a message.");
    await expect(last.locator("[data-answer]")).toHaveCount(0);
  }
  await expect(messages(page).last()).toContainText("It would take: 1");
});

test("decision_plan_write: you write one down, change it, and decide it by key", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  await openPlan(ws, session);
  const part = page.locator('[data-tour-part="decisions"]');
  await expect(part).toContainText("No decisions yet.");
  await page.getByRole("button", { name: "Write a decision" }).click();
  const field = (name: string) => page.getByRole("textbox", { name });
  await expect(field("Question")).toBeFocused();
  await page.keyboard.type("Do we keep the payload?");
  await page.keyboard.press("Enter");
  await expect(part).toContainText("A question needs two answers at least.");
  await expect(field("Answer 1")).toBeFocused();
  await page.keyboard.type("For a month");
  await field("Answer 2").fill("Only its id");
  // It is still there after something else.
  await ws.open("home");
  await openPlan(ws, session);
  await expect(field("Answer 2")).toHaveValue("Only its id");
  expect(await violations(page)).toEqual([]);
  await field("Answer 2").press("Enter");
  const row = rowOf(page, "Do we keep the payload?");
  await expect(row).toContainText("Decision 1. You wrote this down.");
  await expect(
    page.getByRole("button", { name: "Write a decision" }),
  ).toBeFocused();
  const { open } = await ws.call("decisions.list", {
    project_id: project,
    scope: "all",
  });
  const id = open[0]?.id as string;

  // Somebody else changes it while the user does.
  await row.getByRole("button", { name: "More for Decision 1" }).click();
  await page.getByRole("menuitem", { name: "Edit" }).click();
  await expect(field("Question")).toHaveValue("Do we keep the payload?");
  await field("Question").fill("Do we keep the body?");
  await ws.call("decisions.edit", {
    decision_id: id,
    revision: 1,
    question: "Do we keep all of it?",
    answers: ["Yes", "No"],
  });
  await expect(part).toContainText("This was changed while you wrote.");
  await expect(part).toContainText("Do we keep all of it?");
  await expect(field("Question")).toHaveValue("Do we keep the body?");
  await page.getByRole("button", { name: "Save over it" }).click();
  await expect(rowOf(page, "Do we keep the body?")).toBeVisible();
  await becomes(ws, id, { revision: 3 });

  await press(rowOf(page, "Do we keep the body?"), "Answer now");
  const card = cardOf(page, "Do we keep the body?");
  await expect(card).toBeFocused();
  await goesOnIn(card).uncheck();
  await card.focus();
  await expect(card).toContainText("Press 1 or 2 to choose.");
  await page.keyboard.press("2");
  await becomes(ws, id, { decided: { position: 2 } });
  await expect(card).toContainText("Only its id");
  await expect(card).toBeFocused();
});

test("decision_plan_moves: to another plan, dropped, and open again", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, id } = await asked(ws, "Which color?");
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "The other one",
  });
  await openPlan(ws, session);
  const more = () =>
    rowOf(page, "Which color?")
      .getByRole("button", { name: "More for Decision 1" })
      .click();
  const choose = (name: string) => page.getByRole("menuitem", { name }).click();
  await more();
  await choose("Move to...");
  await choose("The other one");
  await becomes(ws, id, { plan_session_id: other });
  await expect(rows(page)).toHaveCount(0);
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await becomes(ws, id, { plan_session_id: session });

  await more();
  await choose("Drop it");
  await becomes(ws, id, { state: "dropped" });
  await expect(rows(page)).toHaveCount(0);
  await page.getByRole("button", { name: /^Dropped/ }).click();
  await press(rowOf(page, "Which color?"), "Open it again");
  await becomes(ws, id, { state: "open" });
  await expect(rowOf(page, "Which color?")).toContainText(/Margo.? asks this/);
  await expect(page.getByRole("button", { name: /^Dropped/ })).toHaveCount(0);

  // Put off it has no mark, and Undo is over once it is answered.
  await press(rowOf(page, "Which color?"), "Answer now");
  await press(rowOf(page, "Which color?"), /^Later/);
  await page.getByRole("menuitem").first().click();
  await expect(rowOf(page, "Which color?")).toContainText("Put off");
  await expect(rows(page).locator(".decision-about svg")).toHaveCount(0);
  await expect(toastOn(page)).toContainText("Undo");
  await press(rowOf(page, "Which color?"), "Answer now");
  await press(rowOf(page, "Which color?"), "Choose answer 1");
  await becomes(ws, id, { decided: { position: 1 } });
  // It would go by itself, but not this soon.
  await expect(toastOn(page)).toHaveCount(0, { timeout: 3_000 });
});

test("decision_from_home: one that no message asked is found in its plan", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  const add = (question: string, session_id?: string) =>
    ws.call("decisions.add", {
      project_id: project,
      ...(session_id && { session_id }),
      question,
      answers: ["Yes", "No"],
    });
  const inPlan = await add("Do we tell support?", session);
  const inNone = await add("Do we tell sales?");
  await come(page);
  for (const { id, question } of [inPlan, inNone]) {
    const text = (question as { text: string }).text;
    const line = linesOn(page).filter({ hasText: text });
    const item = itemOn(page).filter({ hasText: text });
    await expect(line.or(item)).toBeVisible();
    if (await line.isVisible()) await line.click();
    await item.getByRole("button", { name: "More ways to answer" }).click();
    const card = cardOf(page.locator(".plan"), text);
    await expect(card).toBeFocused();
    await expect(card).toBeInViewport();
    await press(card, "Drop it");
    await becomes(ws, id, { state: "dropped" });
    await ws.open("home");
  }
});

test("decision_setting: what it costs is said before agents ask or don't", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await asked(ws, "Which color?");
  await ws.open("projects", "project", project, "settings");
  const asks = page.getByRole("checkbox", {
    name: "Let agents ask for decisions",
  });
  await expect(asks).toBeChecked();
  await expect(asks).toBeEnabled();
  await expect(page.locator(".toggle").filter({ has: asks })).toContainText(
    /open conversations again/,
  );
  await asks.uncheck();
  await expect
    .poll(
      async () =>
        (await ws.call("project.get", { id: project })).decisions_suggest,
    )
    .toBe(false);
  // The one that waits still does.
  await openPlan(ws, session);
  await expect(rowOf(page, "Which color?")).toBeVisible();
});
