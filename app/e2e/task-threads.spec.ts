// What becomes of the tasks that came up in a thread when it ends, and what the
// user is told before. Also of a list of tasks beside a question to the user.

import type { DecisionList, Method, Task, TaskCounts } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Desk, sideBySide } from "./desk.ts";
import { holdBack } from "./held.ts";
import {
  addTask,
  allTasks,
  becomes,
  listed,
  Plan,
  suggest,
  taskText,
} from "./plan.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const button = (at: Locator | Page, name: string | RegExp) =>
  at.getByRole("button", { name, exact: typeof name === "string" });
const thread = (page: Page) => page.locator(".thread");
const facts = (at: Locator) => at.locator(".facts-before li");

const TITLES = [
  "Pay back in part",
  "Pay back twice",
  "Ask why",
  "Log it",
  "Say",
];

const accept = (ws: Workspace, { id, revision }: Task) =>
  ws.call("tasks.accept", { task_id: id, revision });
const countsOf = (ws: Workspace, id: string): Promise<TaskCounts> =>
  ws.call("tasks.counts", { of: "thread", id });

/** A thread beside its session in which an agent has suggested five tasks. */
async function suggested(ws: Workspace) {
  const { project, session } = await ws.answered();
  const desk = new Desk(ws, project, session);
  const { messages } = await ws.quiet(session);
  const { id } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  // This one came up elsewhere, so nothing is said of it.
  await addTask(ws, project, session, "Add a table");
  await suggest(
    ws,
    { session_id: session, thread_id: id },
    "Refunds it is.",
    ...TITLES.map((title) => ({ title, details: "", done_when: "" })),
  );
  await sideBySide(ws, session, id);
  const { suggestions } = await allTasks(ws, project);
  expect(suggestions.map(taskText)).toEqual(TITLES);
  return { desk, project, session, id, page: desk.page, suggestions };
}

test("discard_says_tasks: what is said before a thread is let go is what happens", async ({
  ws,
}) => {
  const { desk, project, session, id, page, suggestions } = await suggested(ws);
  const [part, twice, why, log] = suggestions as [Task, Task, Task, Task];
  const dialog = page.getByRole("dialog");
  const letGo = () => button(thread(page), "Let it go").click();

  // As long as nobody has counted them there is nothing to say yes to.
  const counts = await holdBack(ws.goober, "tasks.counts");
  await letGo();
  await counts.isHeld();
  const yes = dialog.getByRole("button", { name: "Let it go" });
  await expect(yes).toHaveAttribute("aria-disabled", "true");
  await expect(facts(dialog)).toHaveCount(0);
  await counts.letThrough();
  await expect(yes).not.toHaveAttribute("aria-disabled", "true");
  await expect(facts(dialog)).toHaveText([
    "5 task suggestions from it still wait for your yes, and will be skipped.",
  ]);
  // Another window is faster, while this one is asking.
  await accept(ws, part);
  await accept(ws, twice);
  const other = await desk.another("Tax rounding");
  await ws.call("tasks.move", {
    task_id: twice.id,
    revision: twice.revision,
    from_session: session,
    to_session: other.session,
  });
  // One that is done is done, whatever becomes of the thread.
  await accept(ws, log);
  const { id: done, revision } = log;
  await ws.call("tasks.mark_done", { task_id: done, revision });
  await expect(facts(dialog)).toHaveText([
    "2 task suggestions from it still wait for your yes, and will be skipped. The 2 tasks that you added from it stay, set aside until you say what becomes of them. 1 of them isn't in this session's plan any more.",
  ]);
  expect(await countsOf(ws, id)).toMatchObject({
    waiting: 2,
    accepted: 3,
    open: 2,
    open_elsewhere: 1,
  });
  expect(await violations(page)).toEqual([]);
  // To look changes nothing.
  await button(dialog, "Cancel").click();
  await expect(dialog).toHaveCount(0);
  expect(await countsOf(ws, id)).toMatchObject({ waiting: 2, open: 2 });

  await letGo();
  await button(dialog, "Let it go").click();
  await expect(thread(page)).toContainText("You let this go");
  await becomes(ws, part.id, { state: "open", set_aside: true });
  await becomes(ws, twice.id, { state: "open", set_aside: true });
  await becomes(ws, log.id, { state: "done", set_aside: false });
  await becomes(ws, why.id, { state: "dropped" });
  expect((await allTasks(ws, project)).suggestions).toEqual([]);

  // In the thread the suggestions are answered, and nothing can be added.
  const chip = thread(page).locator(".under-open");
  await expect(chip).toContainText("suggested 5 tasks");
  await chip.click();
  await expect(
    thread(page).locator(".suggestion-answered > .task-soft"),
  ).toHaveText([
    "Set aside",
    "Set aside",
    "Not on the list",
    /^Marked done today at /,
    "Not on the list",
  ]);
  await expect(button(thread(page), "Add")).toHaveCount(0);

  // In the plan it is apart from what is to do, until the user says so.
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(page);
  await plan.shows("Add a table");
  const aside = plan.at.getByRole("region", { name: "Set aside 1" });
  await expect(aside).toContainText("Pay back in part");
  await expect(aside).toContainText(
    "It came up in a thread that you let go. It waits here until you say what becomes of it.",
  );
  await expect(aside).not.toContainText("Pay back twice");
  expect(await violations(page)).toEqual([]);
  await button(aside, "Keep on the list").click();
  await plan.shows("Add a table", "Pay back in part");
  await expect(aside).toHaveCount(0);
  // It was the last one there, so the keyboard goes on with the one before it.
  await expect(plan.task("Add a table").locator(".task-open")).toBeFocused();
  await becomes(ws, part.id, { state: "open", set_aside: false });

  // The one that was moved waits where it is.
  await ws.open("projects", "session", other.session, "plan");
  await expect(aside).toContainText("Pay back twice");
  await button(aside, "Drop").click();
  await expect(aside).toHaveCount(0);
  await becomes(ws, twice.id, { state: "dropped" });
});

test("discard_says_tasks: a thread without any says nothing of tasks", async ({
  ws,
}) => {
  const { session } = await ws.answered();
  const { messages } = await ws.quiet(session);
  const { id } = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  await ws.script([{ text: ["Yes."] }]);
  const line = { session_id: session, thread_id: id };
  await ws.call("session.send_message", { ...line, text: "Hm?" });
  await ws.quiet(session, id);
  await sideBySide(ws, session, id);
  const { page } = ws;
  await button(thread(page), "Let it go").click();
  const dialog = page.getByRole("dialog");
  const yes = button(dialog, "Let it go");
  await expect(yes).toBeEnabled();
  await expect(dialog).not.toContainText(/\btasks?\b|suggest|plan/i);
  await page.keyboard.press("Escape");
  await button(thread(page), "Bring it back").click();
  const form = page.locator(".ending");
  await expect(form.getByRole("radio", { name: "Recap" })).toBeVisible();
  await expect(form.locator(".note").last()).toBeVisible();
  await expect(form).not.toContainText(/\btasks?\b|suggest|\bplan\b/i);
});

test("merge_says_tasks: when it comes back they stay as they are", async ({
  ws,
}) => {
  const { project, id, page, suggestions } = await suggested(ws);
  const [part] = suggestions as [Task];
  await accept(ws, part);
  await button(thread(page), "Bring it back").click();
  const form = page.locator(".ending");
  const said =
    "The task that you added from it stays as it is. 4 suggestions from it still wait for your yes in the plan.";
  await expect(facts(form)).toHaveText([said]);
  await form.getByRole("radio", { name: "New session" }).check({ force: true });
  await expect(facts(form)).toHaveText([
    `${said} The plan of the new session starts empty.`,
  ]);
  await form.getByRole("radio", { name: "Recap" }).check({ force: true });
  await form.locator("textarea").fill("Pay it back to the card.");
  const before = await allTasks(ws, project);
  // Only what is said of the thread that they came from is another thing then.
  const merged = (tasks: readonly Task[]) =>
    tasks.map((task) =>
      task.thread_id === id ? { ...task, thread_status: "merged" } : task,
    );
  await button(form, "Bring back the recap").click();
  await expect
    .poll(async () => (await ws.call("thread.get", { id })).status)
    .toBe("merged");
  expect(await allTasks(ws, project)).toEqual({
    ...before,
    tasks: merged(before.tasks),
    suggestions: merged(before.suggestions),
  });
});

/** The app has no page for these yet. */
async function decisions<T>(
  ws: Workspace,
  method: Method,
  params: object,
): Promise<T> {
  const outcome = await ws.goober.call(method, params);
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  return (outcome.result as { value: T }).value;
}

test("suggestions_beside_question: neither is taken, and the message says why", async ({
  ws,
}) => {
  const { project, session } = await ws.answered();
  const desk = new Desk(ws, project, session);
  await desk.show();
  const { page } = desk;
  const say = async (text: string) => {
    await ws.script([{ text: [text] }]);
    await ws.call("session.send_message", {
      session_id: session,
      text: "@margo What now?",
    });
    await ws.quiet(session);
  };
  const question = "DECISION: Which color?\n- Red\n- Blue";
  await say(`${question}\n\n${listed({ title: "Paint it" })}`);
  const last = page.locator(".log .message").last();
  await expect(last).toContainText(
    "A question and tasks in one message can't be read, so neither was added",
  );
  // All of it is still there to read, and nothing offers to add it.
  await expect(last).toContainText("Which color?");
  await expect(last).toContainText("Paint it");
  await expect(last.locator(".under")).toHaveCount(0);
  expect((await allTasks(ws, project)).suggestions).toEqual([]);

  // What the user decided from a message is named when that is deleted.
  await say(question);
  const { open } = await decisions<DecisionList>(ws, "decisions.list", {
    project_id: project,
    scope: "all",
  });
  await decisions(ws, "decisions.answer", {
    decision_id: open[0]?.id,
    revision: open[0]?.revision,
    position: 1,
  });
  await ws.quiet(session);
  // It has folded up, and what the user didn't take isn't shown.
  const asked = page.locator('.log .message[data-author="agent"]').last();
  await expect(asked).toContainText("You decided: Which color?");
  await asked.hover();
  await button(asked, "Delete this message").click();
  const dialog = page.getByRole("dialog");
  await button(dialog, "Delete it for good").click();
  await expect(dialog.locator(".kept li")).toHaveText([
    "1 decision that you made",
    "1 message that told agents of a decision",
  ]);
  await button(dialog, "Delete these too").click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".log")).not.toContainText("You decided");

  // One without an answer that counts is named, too. The message only told of it.
  await say("DECISION: Which size?\n- Small\n- Large");
  const next = await decisions<DecisionList>(ws, "decisions.list", {
    project_id: project,
    scope: "all",
  });
  const { id, revision } = next.open[0] ?? {};
  const shown = { decision_id: id, revision };
  await decisions(ws, "decisions.answer", { ...shown, position: 2 });
  await ws.quiet(session);
  await decisions(ws, "decisions.drop", {
    ...shown,
    state: "decided",
    position: 2,
  });
  const told = page.locator(".log .message").last();
  await expect(told).toContainText("so no answer to it counts: Which size?");
  await told.hover();
  await button(told, "Delete this message").click();
  await button(dialog, "Delete it for good").click();
  await expect(dialog.locator(".kept li")).toHaveText([
    "1 question that is open again or dropped",
    "1 message that told agents of a decision",
  ]);
  // The message has nothing to say any more by now, and this is still to be read.
  await expect(page.locator(".log .message").last()).toContainText(
    "What was said here was deleted for good",
  );
  await expect(dialog.locator(".kept li")).toHaveCount(2);
});
