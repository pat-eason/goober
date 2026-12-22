// Tasks in the plans of several sessions: the list of everything in a project, and
// moving one from a plan to another, also when somebody else was faster.

import type { Locator } from "@playwright/test";
import { Desk } from "./desk.ts";
import { clickAfter } from "./held.ts";
import { addTask, becomes, Plan } from "./plan.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const button = (at: Locator, name: string | RegExp) =>
  at.getByRole("button", { name, exact: typeof name === "string" });
const item = (plan: Plan, name: string) =>
  plan.page.getByRole("menuitem", { name, exact: true });
const said = (plan: Plan) => plan.page.locator(".unseen[role=status]");
const toast = (plan: Plan) =>
  plan.page.getByRole("region", { name: "Message", exact: true });

/** Two open sessions, a closed one and none, each with something to do. */
async function several(ws: Workspace) {
  const desk = await Desk.open(ws);
  const { project, session } = desk;
  const tax = await desk.another("Tax rounding");
  const old = await desk.another("Error states");
  const add = (plan: string | undefined, title: string) =>
    addTask(ws, project, plan, title);
  const tasks = {
    table: await add(session, "Add a table"),
    round: await add(session, "Round per line"),
    agree: await add(tax.session, "Agree on how to round"),
    refused: await add(old.session, "Say why it was refused"),
    form: await add(undefined, "Look at the old form"),
  };
  await ws.call("session.close", { id: old.session });
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(ws.page);
  await expect(plan.tasks).toHaveCount(2);
  return { desk, plan, project, session, tax: tax.session, tasks };
}

/** What is in the group of a session, or of none. */
const group = (plan: Plan, name: string) =>
  plan.at.getByRole("region", { name, exact: true });

async function everything(plan: Plan): Promise<void> {
  await button(plan.at, "Everything in this project").click();
  await expect(plan.at.getByRole("heading").first()).toHaveText(
    "Everything in checkout",
  );
}

/** Somebody points at a task and asks where it can go. */
async function askWhere(plan: Plan, title: string): Promise<void> {
  const row = plan.task(title);
  await row.hover();
  await button(row, /^More for #/).click();
  await item(plan, "Move to...").click();
}

test("project_list_grouped: by session, with what is in none and in closed ones", async ({
  ws,
}) => {
  const { desk, plan, tasks } = await several(ws);
  await expect(plan.at.locator(".plan-covers")).toHaveText(
    "This session's plan: 2 tasks. The project also has 2 tasks in other sessions, and 1 task in no session. Everything in this project",
  );
  await everything(plan);
  // The session that the user comes from, the open ones, the closed ones, none.
  await expect(plan.at.getByRole("heading", { level: 3 })).toHaveText([
    "Payment step",
    "Tax rounding",
    "Error states",
    "No session",
  ]);
  const titles = (name: string) => group(plan, name).locator(".task-title");
  await expect(titles("Payment step")).toHaveText([
    "Add a table",
    "Round per line",
  ]);
  await expect(titles("Tax rounding")).toHaveText(["Agree on how to round"]);
  await expect(titles("No session")).toHaveText(["Look at the old form"]);
  await expect(group(plan, "Error states")).toContainText("Closed");
  expect(await violations(desk.page)).toEqual([]);

  // It can be worked on here, and this leads to nothing that is about one plan.
  await group(plan, "No session").locator(".task-open").click();
  await button(plan.task("Look at the old form"), "Mark done").click();
  await becomes(ws, tasks.form.id, { state: "done" });
  await expect(group(plan, "No session")).toHaveCount(0);
  await expect(
    plan.at.getByRole("button", { name: /hand|confirm|start|compare/i }),
  ).toHaveCount(0);

  await group(plan, "Tax rounding")
    .getByRole("link", { name: "Open its plan" })
    .click();
  await expect(plan.at.getByRole("heading").first()).toHaveText(
    "Tax rounding plan",
  );
  await plan.shows("Agree on how to round");
});

test("task_moves_with_undo: it is in the other plan as it was, and back again", async ({
  ws,
}) => {
  const { desk, plan, session, tax, tasks } = await several(ws);
  const { page } = desk;
  const { id } = tasks.table;
  const before = await ws.call("tasks.get", { id });
  await askWhere(plan, "Add a table");
  const menu = page.getByRole("menu", { name: "Move #1 to another plan" });
  await expect(menu).toContainText("#1Add a table");
  await expect(menu).toContainText(/From the plan of .Payment step. to/);
  // No closed one is offered, and it says why.
  await expect(menu.getByRole("menuitem")).toHaveText([
    "Tax rounding",
    "No session",
  ]);
  await expect(menu).toContainText(
    "Closed sessions aren't here. Open one again to move a task to it.",
  );
  expect(await violations(page)).toEqual([]);
  await item(plan, "Tax rounding").click();
  await plan.shows("Round per line");
  await expect(toast(plan)).toContainText(
    "#1 is in the plan of \u{2068}Tax rounding\u{2069} now.",
  );
  await becomes(ws, id, { plan_session_id: tax });
  const { plan_session_id: _there, ...after } = await ws.call("tasks.get", {
    id,
  });
  expect(before).toEqual({ ...after, plan_session_id: session });
  await expect(plan.at.locator(".plan-covers")).toContainText(
    "This session's plan: 1 task. The project also has 3 tasks in other sessions",
  );

  await button(toast(plan), "Undo").click();
  await plan.shows("Add a table", "Round per line");
  await becomes(ws, id, { plan_session_id: session });

  // Out of all plans, and from there to a session, in the list of everything.
  await askWhere(plan, "Round per line");
  await item(plan, "No session").click();
  await plan.shows("Add a table");
  await expect(toast(plan)).toContainText("#2 is in no plan now.");
  await everything(plan);
  const none = group(plan, "No session");
  await expect(none.locator(".task-open")).toHaveText([
    /Round per line/,
    /Look at the old form/,
  ]);
  await askWhere(plan, "Look at the old form");
  await expect(page.getByRole("menuitem")).toHaveText([
    "Tax rounding",
    "Payment step",
  ]);
  await item(plan, "Payment step").click();
  await expect(group(plan, "Payment step").locator(".task-open")).toHaveText([
    /Add a table/,
    /Look at the old form/,
  ]);
  await becomes(ws, tasks.form.id, { plan_session_id: session });
});

test("task_moves_dependency: what it comes after can stay in the other plan", async ({
  ws,
}) => {
  const { plan, tasks } = await several(ws);
  await ws.call("tasks.set_deps", {
    task_id: tasks.round.id,
    after: [tasks.table.id],
  });
  await expect(plan.task("Round per line")).toContainText("After #1");
  await askWhere(plan, "Add a table");
  await item(plan, "Tax rounding").click();
  await plan.shows("Round per line");
  await expect(plan.task("Round per line")).toContainText(
    "After #1 in another plan",
  );
  await everything(plan);
  // Here the other one is on the page, and still not in this plan.
  await expect(plan.task("Round per line")).toContainText(
    "After #1 in another plan",
  );
});

test("task_moves_out_of_closed: and nothing goes in", async ({ ws }) => {
  const { plan, tax, tasks } = await several(ws);
  await everything(plan);
  const row = plan.task("Say why it was refused");
  await row.hover();
  await expect(row.locator("button:not(.task-open)")).toHaveText([
    "Move to...",
  ]);
  await button(row, "Move to...").click();
  await expect(plan.page.getByRole("menu")).toContainText(
    /From the plan of .Error states. to/,
  );
  await item(plan, "Tax rounding").click();
  await expect(group(plan, "Error states")).toHaveCount(0);
  await becomes(ws, tasks.refused.id, { plan_session_id: tax });
  await expect(toast(plan)).toContainText("#4 is in the plan of");
  await expect(button(toast(plan), "Undo")).toHaveCount(0);

  // Somebody closes the session that it is to go to.
  await askWhere(plan, "Look at the old form");
  await clickAfter(
    ws.goober,
    () => ws.call("session.close", { id: tax }),
    item(plan, "Tax rounding"),
  );
  await expect(plan.task("Look at the old form")).toContainText(
    "\u{2068}Tax rounding\u{2069} is closed by now, so nothing can go into its plan.",
  );
  await expect(group(plan, "Tax rounding")).toContainText("Closed");
  await becomes(ws, tasks.form.id, { plan_session_id: null });
});

test("task_move_refused: when somebody was faster, what is true now is shown", async ({
  ws,
}) => {
  const { plan, session, tax, tasks } = await several(ws);
  const { table, round } = tasks;
  // Somebody else has moved it to a third place.
  await askWhere(plan, "Add a table");
  await clickAfter(
    ws.goober,
    () =>
      ws.call("tasks.move", {
        task_id: table.id,
        revision: 1,
        from_session: session,
        to_session: null,
      }),
    item(plan, "Tax rounding"),
  );
  await expect(toast(plan)).toContainText(
    "#1 is in no plan by now, so it wasn't moved.",
  );
  await expect(button(toast(plan), "Undo")).toHaveCount(0);
  await plan.shows("Round per line");
  await becomes(ws, table.id, { plan_session_id: null });

  // Somebody else has changed what it says.
  await askWhere(plan, "Round per line");
  await clickAfter(
    ws.goober,
    () =>
      ws.call("tasks.edit", {
        task_id: round.id,
        revision: 1,
        title: "Round once, at the end",
        details: "Not in each line.",
        done_when: "",
      }),
    item(plan, "Tax rounding"),
  );
  const row = plan.task("Round once, at the end");
  await expect(row).toContainText(
    "#2 was changed in the meantime, so it wasn't moved. Look at it again.",
  );
  await expect(row).toContainText("Not in each line.");
  await becomes(ws, round.id, { plan_session_id: session, revision: 2 });
  await button(row, "Move to...").click();
  await item(plan, "Tax rounding").click();
  await expect(plan.tasks).toHaveCount(0);
  await becomes(ws, round.id, { plan_session_id: tax });

  // And before the way back was taken. This window knows it by then, and the way
  // back is still the one from where the user has put it.
  await ws.call("tasks.move", {
    task_id: round.id,
    revision: 2,
    from_session: tax,
    to_session: null,
  });
  await expect(plan.at.locator(".plan-covers")).toContainText(
    "3 tasks in no session",
  );
  await button(toast(plan), "Undo").click();
  await expect(toast(plan)).toContainText(
    "#2 is in no plan by now, so it wasn't moved.",
  );
  await becomes(ws, round.id, { plan_session_id: null });
});

test("task_moves_with_draft: what is being written goes along", async ({
  ws,
}) => {
  const { plan, tasks } = await several(ws);
  const row = plan.task("Add a table");
  await row.locator(".task-open").click();
  await button(row, "Edit").click();
  await row.getByRole("textbox", { name: "Details" }).fill("Mine.");
  await askWhere(plan, "Add a table");
  await item(plan, "Tax rounding").click();
  await plan.shows("Round per line");
  await expect(plan.at.locator(".task-stray")).toHaveCount(0);
  await expect(plan.at.getByRole("textbox")).toHaveCount(0);
  await everything(plan);
  const there = group(plan, "Tax rounding");
  const details = there.getByRole("textbox", { name: "Details" });
  await expect(details).toHaveValue("Mine.");
  await button(there, "Save").click();
  await expect(there).toContainText("Mine.");
  await becomes(ws, tasks.table.id, { revision: 2 });
});

test("task_moves_keys: without a mouse, one after the other", async ({
  ws,
}) => {
  const { desk, plan, tax, tasks } = await several(ws);
  const { page } = desk;
  const keys = async (...all: string[]) => {
    for (const key of all) await page.keyboard.press(key);
  };
  const first = plan.task("Add a table");
  await first.locator(".task-open").focus();
  await keys("Tab", "Tab", "Enter");
  await expect(item(plan, "Mark done")).toBeFocused();
  await keys("m");
  await expect(item(plan, "Move down")).toBeFocused();
  await keys("m", "m");
  await expect(item(plan, "Move to...")).toBeFocused();
  await keys("Enter");
  await expect(item(plan, "Tax rounding")).toBeFocused();
  // Escape goes one step back, to what the menu was opened from.
  await keys("Escape");
  await expect(button(first, /^More for #1/)).toBeFocused();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await keys("Enter", "End", "ArrowUp", "Enter", "t", "Enter");
  await plan.shows("Round per line");
  await expect(plan.task("Round per line").locator(".task-open")).toBeFocused();
  await expect(said(plan)).toHaveText(
    "#1 is in the plan of \u{2068}Tax rounding\u{2069} now. You can undo this.",
  );
  await becomes(ws, tasks.table.id, { plan_session_id: tax });
});

test("task_moves_elsewhere: another window moves one, and both lists say so", async ({
  ws,
}) => {
  const { plan, session, tax, tasks } = await several(ws);
  const move = (from_session: string | null, to_session: string | null) =>
    ws.call("tasks.move", {
      task_id: tasks.round.id,
      revision: 1,
      from_session,
      to_session,
    });
  await plan.task("Add a table").locator(".task-open").focus();
  await move(session, tax);
  await plan.shows("Add a table");
  await expect(plan.task("Add a table").locator(".task-open")).toBeFocused();
  await expect(toast(plan)).toHaveCount(0);
  await everything(plan);
  await expect(group(plan, "Tax rounding").locator(".task-title")).toHaveText([
    "Round per line",
    "Agree on how to round",
  ]);
  await move(tax, null);
  await expect(group(plan, "No session").locator(".task-title")).toHaveText([
    "Round per line",
    "Look at the old form",
  ]);
});
