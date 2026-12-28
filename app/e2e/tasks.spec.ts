// The tasks in the plan of a session: what somebody does with them, with the mouse
// and with the keys, and what happens when somebody else does something too.

import type { Task } from "@goober/protocol";
import type { Locator } from "@playwright/test";
import { Desk } from "./desk.ts";
import { addTask, allTasks, becomes, Plan, suggest } from "./plan.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

const LIVE = 60;

/** A session with a plan, in front of the user. */
async function planned(
  ws: Workspace,
  ...tasks: Parameters<typeof addTask>[3][]
) {
  const desk = await Desk.open(ws);
  const added: Task[] = [];
  for (const said of tasks)
    added.push(await addTask(ws, desk.project, desk.session, said));
  await ws.open("projects", "session", desk.session, "plan");
  const plan = new Plan(ws.page);
  await expect(plan.tasks).toHaveCount(tasks.length);
  return { desk, plan, added };
}

const button = (at: Locator, name: string | RegExp) =>
  at.getByRole("button", { name, exact: typeof name === "string" });

/** The line of a task that opens it. */
const head = (row: Locator) => row.locator(".task-open");

const listed = async (ws: Workspace, project: string): Promise<string[]> =>
  (await allTasks(ws, project)).tasks.map(({ title }) =>
    title === "purged" ? title : title.text,
  );

/** From the menu of a task, which its row shows when somebody points at it. */
async function choose(plan: Plan, title: string, item: string): Promise<void> {
  const row = plan.task(title);
  await row.hover();
  await button(row, /^More for #/).click();
  await plan.page.getByRole("menuitem", { name: item, exact: true }).click();
}

const said = (ws: Workspace) => ws.page.locator(".unseen[role=status]");

test("tasks_first_one: an empty plan says how a task comes about, and takes one", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws);
  const { page } = desk;
  await expect(plan.at).toContainText(
    "No tasks yet. Agents suggest them in the conversation and you add them, or you write one yourself.",
  );
  await expect(page.locator("[data-tour-part=tasks-tab]")).toHaveCount(1);
  // The form is there, and doesn't take the keyboard from anybody.
  const title = plan.at.getByRole("textbox", { name: "New task" });
  await expect(title).toBeVisible();
  await expect(title).not.toBeFocused();
  await expect(plan.at.getByRole("textbox")).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  await title.press("Enter");
  await expect(plan.at).toContainText("It needs a title.");
  await title.fill("Add a table");
  await expect(plan.at).not.toContainText("It needs a title.");
  await title.press("Enter");
  await plan.shows("Add a table");
  await expect(said(ws)).toHaveText("#1 is on the list.");
  // The next one can be written at once, with more of it.
  await expect(title).toBeFocused();
  await expect(title).toHaveValue("");
  await button(plan.at, "Add details").click();
  await expect(plan.at.getByRole("textbox", { name: "Details" })).toBeFocused();
  await title.fill("Fill the table");
  await plan.at
    .getByRole("textbox", { name: "Details" })
    .fill("From the file.");
  await plan.at
    .getByRole("textbox", { name: "Done when" })
    .fill("It has 12 rows.");
  await page.keyboard.press("Meta+Enter");
  await plan.shows("Add a table", "Fill the table");
  await page.keyboard.press("Escape");
  await expect(plan.at.getByRole("textbox")).toHaveCount(0);
  await expect(button(plan.at, "Add a task")).toBeFocused();
  const { tasks } = await allTasks(ws, desk.project);
  expect(tasks[1]).toMatchObject({
    details: { text: "From the file." },
    done_when: { text: "It has 12 rows." },
    plan_session_id: desk.session,
    source: { kind: "user" },
    state: "open",
  });
  expect(await violations(page)).toEqual([]);
});

test("tasks_edit: what was changed is shown, and what it said before is kept", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(ws, {
    title: "Add a table",
    details: "With one column.",
  });
  const row = plan.task("Add a table");
  await head(row).click();
  await expect(row).toContainText("With one column.");
  await expect(row).toContainText("No one wrote when this is done.");
  await expect(row).toContainText("Added by you.");
  await expect(row).not.toContainText("What it said before");
  await button(row, "Edit").click();
  const title = row.getByRole("textbox", { name: "Title" });
  await expect(title).toBeFocused();
  await title.fill("Add two tables");
  await row
    .getByRole("textbox", { name: "Done when" })
    .fill("Both have a key.");
  await button(row, "Save").click();
  await plan.shows("Add two tables");
  const now = plan.task("Add two tables");
  await expect(now).toContainText("Both have a key.");
  await expect(head(now)).toBeFocused();
  await becomes(ws, added[0]?.id as string, { revision: 2 });

  await button(now, "What it said before").click();
  const before = now.locator(".task-versions > li");
  await expect(before).toHaveCount(1);
  await expect(before).toContainText("Add a table");
  await expect(before).toContainText(/^You, today at/);
  expect(await violations(desk.page)).toEqual([]);
  // Going back is a change like any other, which the user sees first.
  await button(before, "Edit with these words").click();
  await expect(now.getByRole("textbox", { name: "Title" })).toHaveValue(
    "Add a table",
  );
  await button(now, "Save").click();
  await plan.shows("Add a table");
  await becomes(ws, added[0]?.id as string, { revision: 3 });
});

test("tasks_order: up and down, to the ends, and with the mouse", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws, "One", "Two", "Three", "Four");
  const { page } = desk;
  const order = async (...titles: string[]) => {
    await plan.shows(...titles);
    await expect.poll(() => listed(ws, desk.project)).toEqual(titles);
  };
  await choose(plan, "Three", "Move up");
  await order("One", "Three", "Two", "Four");
  await expect(said(ws)).toHaveText("#3 is in place 2 of 4.");
  await choose(plan, "One", "Move to the end");
  await order("Three", "Two", "Four", "One");
  await choose(plan, "Four", "Move to the top");
  await order("Four", "Three", "Two", "One");

  // By its handle, to right above the second one.
  const row = plan.task("One");
  await row.hover();
  const from = await row.locator(".task-grip").boundingBox();
  const to = await plan.task("Three").boundingBox();
  if (from === null || to === null) throw new Error("there is no handle");
  const x = from.x + from.width / 2;
  await page.mouse.move(x, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, to.y + 4, { steps: 6 });
  await expect(plan.task("Three")).toHaveAttribute("data-drop", "before");
  await page.mouse.up();
  await order("Four", "One", "Three", "Two");
  // Letting go of it with Escape leaves everything where it is.
  await plan.task("Two").hover();
  const grip = await plan.task("Two").locator(".task-grip").boundingBox();
  if (grip === null) throw new Error("there is no handle");
  await page.mouse.move(x, grip.y + grip.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, to.y - 20, { steps: 6 });
  await expect(plan.at.locator("[data-drop]")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(plan.at.locator("[data-drop]")).toHaveCount(0);
  await page.mouse.up();
  await order("Four", "One", "Three", "Two");
});

test("tasks_after: one that waits for another says so, and stays below it", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(ws, "One", "Two", "Three");
  const [one, , three] = added;
  await choose(plan, "Three", "Comes after...");
  const row = plan.task("Three");
  const first = row.getByRole("checkbox", { name: /#1/ });
  await expect(first).toBeFocused();
  await desk.page.keyboard.press("Space");
  await becomes(ws, three?.id as string, { after: [one?.id as string] });
  await expect(row).toContainText("After #1.");
  await row.getByRole("checkbox", { name: /#2/ }).check();
  await expect(row).toContainText("After #1 and #2.");
  expect(await violations(desk.page)).toEqual([]);
  await button(row, "Close").click();
  await head(row).click();
  // Both are on the closed row, for whoever reads down the list.
  await expect(row.locator(".task-notes > span")).toHaveText([
    "After #1 and #2",
    "No one wrote when this is done",
  ]);

  await choose(plan, "Three", "Move to the top");
  await expect(row).toContainText(
    "Not moved. #3 comes after #1, so it has to stay below it.",
  );
  await plan.shows("One", "Two", "Three");
  // What is marked as done is nothing to wait for.
  await plan.task("One").hover();
  await button(plan.task("One"), "Mark done").click();
  await expect(row.locator(".task-notes > span").first()).toHaveText(
    "After #2",
  );
});

test("tasks_done: only a click marks one done, and that can be undone", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(ws, "One", "Two");
  const { page } = desk;
  const one = added[0]?.id as string;
  await plan.task("One").hover();
  await button(plan.task("One"), "Mark done").click();
  await plan.shows("Two");
  await becomes(ws, one, { state: "done" });
  await expect(page.locator(".toast")).toContainText("You marked #1 done.");
  await button(page.locator(".toast"), "Undo").click();
  await plan.shows("One", "Two");
  await becomes(ws, one, { state: "open", done_at: null });

  await head(plan.task("One")).click();
  await button(plan.task("One"), "Mark done").click();
  await plan.shows("Two");
  await expect(head(plan.task("Two"))).toBeFocused();
  const past = plan.at.locator("[data-past=done]");
  await button(past, /^Marked done 1/).click();
  await expect(past.locator(".task-state")).toHaveText(
    /^Marked done today at \d+:\d\d [AP]M$/,
  );
  expect(await violations(page)).toEqual([]);
  await past.locator("[data-task]").hover();
  await button(past, "Open again").click();
  await plan.shows("One", "Two");
  await expect(past).toHaveCount(0);
});

test("tasks_drop: a dropped one is off the list, and its words can come back", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(
    ws,
    { title: "One", details: "All of it.", done_when: "It is there." },
    "Two",
  );
  await choose(plan, "One", "Drop");
  await plan.shows("Two");
  await becomes(ws, added[0]?.id as string, { state: "dropped" });
  await expect(desk.page.locator(".toast")).toContainText(
    'You dropped #1. Its words are kept under "Off the list".',
  );
  const past = plan.at.locator("[data-past=dropped]");
  await button(past, /^Off the list 1/).click();
  await expect(past.locator(".task-state")).toHaveCount(0);
  await past.locator("[data-task]").hover();
  await button(past, "Add again").click();
  await plan.shows("Two", "One");
  await expect(said(ws)).toHaveText("It is on the list again, as #3.");
  const { tasks } = await allTasks(ws, desk.project);
  expect(tasks[1]).toMatchObject({
    number: 3,
    details: { text: "All of it." },
    done_when: { text: "It is there." },
    plan_session_id: desk.session,
  });
});

test("tasks_inert: what somebody wrote in a task does nothing", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws, "One");
  const { page } = desk;
  const bad = {
    title: "<img src=x onerror=alert(1)> [here](javascript:alert(1))",
    details:
      "Say \u{1b}[31mred\u{1b}[0m, then https://example.com/a\nand <a href='https://example.com'>this</a>\u{202e}.",
    done_when: "<script>alert(1)</script> \u{200b}",
  };
  page.on("dialog", () => {
    throw new Error("something in a task ran");
  });
  await addTask(ws, desk.project, desk.session, bad);
  const row = plan.task("onerror");
  await expect(row.locator(".task-title")).toHaveText(bad.title);
  await head(row).click();
  await expect(row).toContainText("https://example.com/a");
  await expect(row).toContainText("<a href='https://example.com'>this</a>");
  await expect(row).toContainText("<U+202E>");
  await expect(row).toContainText("<script>alert(1)</script>");
  await expect(row).toContainText("Some characters in it can't be seen");
  await expect(plan.at.locator("img, script, .tasks a")).toHaveCount(0);
  const all = await plan.at.innerText();
  for (const hidden of ["\u{1b}", "\u{202e}", "\u{200b}"])
    expect(all).not.toContain(hidden);
  expect(await violations(page)).toEqual([]);
});

test("tasks_source: who suggested it, and the way to the message", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const message = await suggest(ws, { session_id: session }, "This, then.", {
    title: "Add a table",
    done_when: "It has a key.",
  });
  const [found] = (await allTasks(ws, project)).suggestions;
  await ws.call("tasks.accept", {
    task_id: found?.id as string,
    revision: found?.revision as number,
  });
  await ws.open("projects", "session", session, "plan");
  const plan = new Plan(ws.page);
  const row = plan.task("Add a table");
  await head(row).click();
  await expect(row).toContainText(
    "Suggested by \u{2068}Margo\u{2069} in \u{2068}Payment step\u{2069}.",
  );
  await button(row, "See the message").click();
  await expect(
    ws.page.locator(`.message[data-message="${message}"]`),
  ).toBeInViewport();
});

test("tasks_draft_kept: what is being written outlives other tabs and other sessions", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws, "One");
  const { page } = desk;
  const other = await desk.another("Receipts");
  await head(plan.task("One")).click();
  await button(plan.task("One"), "Edit").click();
  const details = plan.at.getByRole("textbox", { name: "Details" });
  await details.fill("Not yet saved.");
  await button(plan.at, "Add a task").click();
  await plan.at.getByRole("textbox", { name: "New task" }).fill("Half a tho");

  await desk.tab("Payment step, Session").click();
  await expect(plan.at).toHaveCount(0);
  await other.show();
  await ws.open("projects", "session", desk.session, "plan");
  await expect(details).toHaveValue("Not yet saved.");
  const fresh = plan.at.getByRole("textbox", { name: "New task" });
  await expect(fresh).toHaveValue("Half a tho");
  await page.reload();
  await expect(details).toHaveValue("Not yet saved.");
  await expect(fresh).toHaveValue("Half a tho");
  // A plan of another session has nothing of it.
  await ws.open("projects", "session", other.session, "plan");
  await expect(fresh).toHaveValue("");
  await ws.open("projects", "session", desk.session, "plan");

  // Giving it up is one step, and so is the way back.
  await fresh.press("Escape");
  await expect(fresh).toHaveCount(0);
  await button(page.locator(".toast"), "Undo").click();
  await expect(fresh).toHaveValue("Half a tho");

  // The app is quit.
  await ws.restart();
  await ws.open("projects", "session", desk.session, "plan");
  const box = (name: string) =>
    ws.page.locator(".plan").getByRole("textbox", { name });
  await expect(box("Details")).toHaveValue("Not yet saved.");
  await expect(box("New task")).toHaveValue("Half a tho");
});

test("tasks_changed_elsewhere: a change by somebody else never overwrites what is being written", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(ws, "One", "Two");
  const one = added[0]?.id as string;
  const row = plan.at.locator(`[data-task="${one}"]`);
  await head(row).click();
  await button(row, "Edit").click();
  const details = row.getByRole("textbox", { name: "Details" });
  await details.fill("Mine.");
  const theirs = (revision: number, details: string) =>
    ws.call("tasks.edit", {
      task_id: one,
      revision,
      title: "One, but other",
      details,
      done_when: "",
    });
  await theirs(1, "Theirs.");
  const changed = row.getByRole("region");
  await expect(changed).toContainText(
    "#1 was changed while you were writing. It says this now:",
  );
  await expect(changed).toContainText("Theirs.");
  await expect(details).toHaveValue("Mine.");
  await expect(details).toBeFocused();
  await expect(button(row, "Save")).toBeDisabled();
  await details.press("Meta+Enter");
  await becomes(ws, one, { revision: 2 });
  expect(await violations(desk.page)).toEqual([]);

  await button(changed, "Keep what I wrote").click();
  await expect(changed).toHaveCount(0);
  await button(row, "Save").click();
  await becomes(ws, one, { revision: 3, details: { text: "Mine." } });

  // And the other way round.
  await button(row, "Edit").click();
  await details.fill("Mine again.");
  await theirs(3, "Theirs again.");
  await button(changed, "Take what it says now").click();
  await expect(details).toHaveCount(0);
  await expect(row).toContainText("Theirs again.");
  await expect(row).not.toContainText("Mine again.");
});

test("tasks_gone_elsewhere: what was being written stays when its task goes", async ({
  ws,
}) => {
  const { desk, plan, added } = await planned(ws, "One", "Two");
  const [one, two] = added as [Task, Task];
  const other = await desk.another("Receipts");
  for (const { id, number } of [one, two]) {
    const row = plan.at.locator(`[data-task="${id}"]`);
    await head(row).click();
    await button(row, "Edit").click();
    await row.getByRole("textbox", { name: "Details" }).fill(`Mine ${number}.`);
  }
  await ws.call("tasks.drop", { task_id: one.id, revision: 1 });
  await ws.call("tasks.move", {
    task_id: two.id,
    revision: 1,
    from_session: desk.session,
    to_session: other.session,
  });
  const strays = plan.at.locator(".task-stray");
  await expect(strays).toHaveCount(2);
  await expect(plan.tasks).toHaveCount(0);
  const dropped = strays.filter({ hasText: "#1 isn't on the list any more." });
  const moved = strays.filter({
    hasText: "#2 is in the plan of \u{2068}Receipts\u{2069} now.",
  });
  await expect(dropped.getByRole("textbox", { name: "Details" })).toHaveValue(
    "Mine 1.",
  );
  expect(await violations(desk.page)).toEqual([]);
  await button(dropped, "Add as a new task").click();
  await plan.shows("One");
  await button(moved, "Save").click();
  await expect(strays).toHaveCount(0);
  await expect
    .poll(async () => (await ws.call("tasks.get", { id: two.id })).details)
    .toMatchObject({ text: "Mine 2." });
});

test("tasks_limit_named: a full project says so, and leads to where there is room to make", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws, "One");
  for (let more = 1; more < LIVE; more++)
    await addTask(ws, desk.project, undefined, `Other ${more}`);
  await button(plan.at, "Add a task").click();
  const title = plan.at.getByRole("textbox", { name: "New task" });
  await title.fill("One too many");
  await title.press("Enter");
  const form = plan.at.locator(".task-new");
  await expect(form).toContainText(
    `Not added. \u{2068}checkout\u{2069} has ${LIVE} tasks that aren't done, and there is no room for more. Mark some done, or drop what you don't need.`,
  );
  await expect(title).toHaveValue("One too many");
  await expect(form.getByRole("button", { name: /Everything/ })).toHaveCount(1);
  await button(form, "Everything in this project").click();
  await expect(plan.at.getByRole("heading").first()).toHaveText(
    "Everything in checkout",
  );
});

test("tasks_keys: all of it without a mouse", async ({ ws }) => {
  const { desk, plan } = await planned(ws, "One", "Two", "Three");
  const { page } = desk;
  const keys = async (...all: string[]) => {
    for (const key of all) await page.keyboard.press(key);
  };
  const isAt = (number: number) =>
    expect(button(plan.at, new RegExp(`^#${number}\\b`))).toBeFocused();
  await page.getByRole("tabpanel", { name: "Plan" }).focus();
  await keys("Tab");
  await expect(button(plan.at, /^Hand off to /)).toBeFocused();
  await keys("Tab");
  await expect(button(plan.at, "Write it yourself")).toBeFocused();
  await keys("Tab");
  await expect(button(plan.at, "Write a decision")).toBeFocused();
  await keys("Tab");
  await expect(button(plan.at, "Add a task")).toBeFocused();
  await keys("Tab");
  await isAt(1);
  await keys("ArrowDown", "ArrowDown");
  await isAt(3);
  await keys("Alt+ArrowUp");
  await plan.shows("One", "Three", "Two");
  await isAt(3);
  await keys("Home");
  await isAt(1);
  // One stop for each row, until the keyboard is in one.
  await keys("Tab");
  await expect(button(plan.task("One"), "Mark done")).toBeFocused();
  await keys("Tab");
  await expect(button(plan.task("One"), /^More for/)).toBeFocused();
  await keys("Enter");
  await expect(page.getByRole("menuitem", { name: "Mark done" })).toBeFocused();
  await keys("Escape");
  await expect(button(plan.task("One"), /^More for/)).toBeFocused();
  await keys("Shift+Tab", "Shift+Tab");
  await isAt(1);
  await keys("Enter", "Tab", "Tab", "Tab", "Enter");
  await expect(plan.at.getByRole("textbox", { name: "Title" })).toBeFocused();
  await page.keyboard.type("!");
  await keys("Meta+Enter");
  await plan.shows("One!", "Three", "Two");
  await isAt(1);
  // Past its menu, and past what it said before.
  await keys("Tab", "Tab", "Tab", "Enter");
  await plan.shows("Three", "Two");
  await isAt(3);
});

test("tasks_closed: the plan of a closed session can only be read", async ({
  ws,
}) => {
  const { desk, plan } = await planned(ws, "One", "Two");
  await plan.task("Two").hover();
  await button(plan.task("Two"), "Mark done").click();
  await plan.shows("One");
  await ws.call("session.close", { id: desk.session });
  await expect(button(plan.at, "Add a task")).toHaveCount(0);
  await button(plan.at, /^Marked done 1/).click();
  await head(plan.task("One")).click();
  // All that is left is to take one out of it.
  await expect(plan.at.locator(".tasks button:not(.task-open)")).toHaveText([
    "Move to...",
  ]);
  await expect(plan.at.locator(".task-grip")).toHaveCount(0);
  await expect(plan.at.getByRole("textbox")).toHaveCount(0);
});
