// What a coding tool was asked for can be read again, long after the start: from the
// plan, from the task and from the tab of the build. It is what was sent, and what
// has changed since is said beside it. With a stand-in for the tool.

import type { CodingRun, Task } from "@goober/protocol";
import { Desk } from "./desk.ts";
import { Handoff } from "./handoff.ts";
import { addTask, becomes, Plan, suggest } from "./plan.ts";
import { startRun } from "./tools.ts";
import { askDecision } from "./waiting.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const BUTTON = {
  title: "Add a refund button",
  details: "Below the total on the order page.\nNot for gift cards.",
  done_when: "A click gives the money back once.",
};
/** What every text begins with. The page says that it isn't there. */
const FIRST_LINE = "The user sent the text below from Goober.\n\n";

/** With the one task that is in the plan, as somebody does it who has read that. */
async function started(it: Handoff): Promise<CodingRun> {
  await it.show("plan");
  await expect(new Plan(it.page).tasks).toHaveCount(1);
  await it.fromPlan.click();
  return it.confirmAndStart(1);
}

const planOn = ({ page }: Workspace) => page.locator(".plan");
const buildsOn = (ws: Workspace) =>
  planOn(ws).getByRole("region", { name: /^Handed off/ });
const askedOn = (ws: Workspace) => planOn(ws).locator(".handoff-again");
const heading = (ws: Workspace) =>
  planOn(ws).getByRole("heading", { level: 2 });

test("asked_again: the text that was sent, word for word, and what became of it since", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  const { id } = await addTask(ws, it.project, it.session, BUTTON);
  const run = await started(it);
  const { text: given } = await it.given(run);

  // At the end of the plan there is a line for it, and it leads to the text.
  await it.button("Back to the plan").click();
  await expect(buildsOn(ws).getByRole("listitem")).toHaveText(
    /^Claude Code, today at .* [AP]M1 task\. It runs in a tab of its own\.$/,
  );
  await buildsOn(ws).getByRole("link").click();
  await expect(heading(ws)).toHaveText("Handed off to Claude Code");
  const text = askedOn(ws).locator(".handoff-text");
  const shown = (await text.textContent()) ?? "";
  expect(FIRST_LINE + shown).toBe(given);
  // Nobody has said that it is done, so neither does this.
  await expect(askedOn(ws)).not.toContainText(/You marked it done|It is open/);
  expect(await violations(page)).toEqual([]);

  // Its words are changed and it is marked, by somebody else and in the app. What
  // was sent stays what it was.
  const { revision } = await ws.call("tasks.get", { id });
  await ws.call("tasks.edit", {
    ...BUTTON,
    task_id: id,
    revision,
    title: "Add no button",
  });
  await expect(askedOn(ws)).toContainText(
    "Its words were changed since. Here it says what it said then.",
  );
  const now = await ws.call("tasks.get", { id });
  await ws.call("tasks.mark_done", { task_id: id, revision: now.revision });
  await expect(askedOn(ws)).toContainText("You marked it done.");
  await expect(askedOn(ws)).toContainText(BUTTON.title);
  await expect(askedOn(ws)).not.toContainText("Add no button");
  expect(await text.textContent()).toBe(shown);

  // It is a place of its own: there after the page was loaded again, and Back leads
  // to where the user came from.
  await page.reload();
  await expect(heading(ws)).toHaveText("Handed off to Claude Code");
  await expect.poll(() => text.textContent()).toBe(shown);
  await planOn(ws).getByRole("button", { name: "Back to the plan" }).click();
  await expect(buildsOn(ws)).toBeVisible();
  await page.goBack();
  await expect(heading(ws)).toHaveText("Handed off to Claude Code");
});

test("asked_again: the task and the tab of the build lead there", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  const desk = new Desk(ws, it.project, it.session);
  await addTask(ws, it.project, it.session, BUTTON);
  await addTask(ws, it.project, it.session, "Write the receipt");
  await it.fromTop.click();
  await it.button("Not this time: #2").click();
  const run = await it.confirmAndStart(1);
  await it.button("Back to the plan").click();

  // Only the one that was in it says so.
  const rowOf = (title: string) =>
    planOn(ws).locator("[data-task]").filter({ hasText: title });
  await rowOf("Write the receipt").locator(".task-open").click();
  await rowOf(BUTTON.title).locator(".task-open").click();
  await expect(rowOf(BUTTON.title)).toContainText(
    /Claude Code was asked for this today at .* [AP]M\. What it was asked for/,
  );
  await expect(rowOf("Write the receipt")).not.toContainText("was asked for");
  await rowOf(BUTTON.title)
    .getByRole("link", { name: "What it was asked for" })
    .click();
  await expect(askedOn(ws)).toContainText(
    "It was started without one open task of the plan. It stayed on the list.",
  );

  // From the menu of its tab, wherever the plan is.
  await desk.show();
  const tab = desk.tab("Claude Code");
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "What it was asked for" }).click();
  await expect(heading(ws)).toHaveText("Handed off to Claude Code");

  // And from what is left of it, once its program has ended.
  await it.ends(run);
  await desk.show();
  await tab.click();
  await page
    .getByRole("tabpanel")
    .getByRole("button", { name: "What it was asked for" })
    .click();
  await expect(planOn(ws).locator(".plan-header")).toContainText(
    "Its program has ended since.",
  );
});

test("asked_again: nothing leads there from one that the user has started themselves", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  await addTask(ws, it.project, it.session, BUTTON);
  const { id } = await startRun(ws, it.project);
  const desk = new Desk(ws, it.project, it.session);
  await ws.call("tasks.of_run", { id }).then(({ kickoff }) => {
    expect(kickoff).toBeNull();
  });
  // Its address, as somebody could have kept it.
  await page.evaluate((hash) => {
    location.hash = hash;
  }, `#/projects/session/${it.session}/plan/run/${id}`);
  await expect(planOn(ws)).toContainText(
    "Nothing was handed off to this one. What it should do was typed into its terminal.",
  );
  await planOn(ws).getByRole("button", { name: "Back to the plan" }).click();
  await expect(
    planOn(ws).getByRole("heading", { name: "Tasks" }),
  ).toBeVisible();
  await expect(buildsOn(ws)).toHaveCount(0);
  await expect(desk.tab("Claude Code")).toHaveCount(0);
});

test("asked_again: where not all of it can be shown word for word, it says so", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { about } = await askDecision(ws, it.session, "Which color?");
  const id = about.decision_id as string;
  await addTask(ws, it.project, it.session, BUTTON);
  await it.show();
  await started(it);
  await it.button("Back to the plan").click();
  await expect(buildsOn(ws)).toContainText("1 task and 1 decision.");
  await buildsOn(ws).getByRole("link").click();
  await expect(askedOn(ws)).toContainText(
    "Goober can't show the whole text of this one word for word.",
  );
  await expect(askedOn(ws).locator(".handoff-text")).toHaveCount(0);
  // Every word of what is known is there.
  for (const words of [
    BUTTON.title,
    "Not for gift cards.",
    BUTTON.done_when,
    "Which color?",
    "It was open then, so the tool was told to ask you.",
  ])
    await expect(askedOn(ws)).toContainText(words);
  expect(await violations(ws.page)).toEqual([]);

  // Decided afterwards. The tool wasn't told that, and it says so.
  const { revision } = await ws.call("decisions.get", { id });
  await ws.call("decisions.answer", { decision_id: id, revision, position: 2 });
  await expect(askedOn(ws)).toContainText("You have decided it since: Blue");
});

test("asked_again: what was deleted for good is gone here too", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const message = await suggest(
    ws,
    { session_id: it.session },
    "One thing.",
    // An agent writes each of them in one line.
    { ...BUTTON, details: "Not for gift cards." },
  );
  const { suggestions } = await ws.call("tasks.list", {
    project_id: it.project,
    scope: "all",
  });
  const { id, revision } = suggestions[0] as Task;
  await ws.call("tasks.accept", { task_id: id, revision });
  await becomes(ws, id, { state: "open" });
  await it.show();
  await started(it);
  await it.button("Back to the plan").click();
  await buildsOn(ws).getByRole("link").click();
  await expect(askedOn(ws)).toContainText("Not for gift cards.");

  await ws.call("message.purge", { id: message, copies: true });
  await expect(askedOn(ws)).toContainText(
    "Some of it was deleted for good since, and it says where.",
  );
  await expect(askedOn(ws)).toContainText("(This text was deleted.)");
  for (const words of [BUTTON.title, "Not for gift cards.", BUTTON.done_when])
    await expect(planOn(ws)).not.toContainText(words);
});
