// The check of the open tasks, before a coding tool is asked for them: every word
// of them is on the screen once before they count as confirmed. Only what the user
// has read is confirmed, and only by a click that was meant for it.

import type { Task } from "@goober/protocol";
import { Desk, paneOf, splitOf, tabOf } from "./desk.ts";
import { Handoff } from "./handoff.ts";
import { countCalls, holdBack } from "./held.ts";
import { addTask, becomes, listed, Plan, suggest } from "./plan.ts";
import { askDecision, asking } from "./waiting.ts";
import {
  expect,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** Each is higher than what a small window has room for beside another one. */
const TASKS = [
  "Add a refund button",
  "Send the refund",
  "Show refunds that failed",
].map((title) => ({
  title,
  details: Array.from(
    { length: 8 },
    (_, at) => `Line ${at + 1} of what to do for it.`,
  ).join("\n"),
  done_when: `The last word on "${title}".`,
}));

async function planned(ws: Workspace): Promise<Handoff> {
  const it = await Handoff.open(ws);
  for (const each of TASKS) await addTask(ws, it.project, it.session, each);
  return it;
}

/** From the plan, once that shows all of them. */
async function toCheck(it: Handoff, tasks: number): Promise<void> {
  await it.show("plan");
  await expect(new Plan(it.page).tasks).toHaveCount(tasks);
  await it.fromPlan.click();
  await expect(tasksOn(it)).toHaveCount(tasks);
}

const tasksOn = (it: Handoff) => it.at.locator("ol.handoff-tasks > li");
const taskOn = (it: Handoff, title: string) =>
  it.at.locator(".handoff-task").filter({ hasText: title });
const lastWords = (it: Handoff, title: string) =>
  it.at.getByText(`The last word on "${title}".`);
/** Those that have to be read before anything can be confirmed. */
const unread = (it: Handoff) => it.at.locator("li:has([data-unread])");

/** What another client does to one of them. */
const now = (ws: Workspace, { id }: Pick<Task, "id">) =>
  ws.call("tasks.get", { id });
/** A yes to what an agent suggested. There is one. */
async function accept(ws: Workspace, project_id: string): Promise<Task> {
  const all = await ws.call("tasks.list", { project_id, scope: "all" });
  const { id: task_id, revision, suggestion } = all.suggestions[0] as Task;
  const about = suggestion?.target;
  return ws.call("tasks.accept", {
    task_id,
    revision,
    ...(about && { replaces_revision: about.revision }),
  });
}
async function edit(
  ws: Workspace,
  task: Pick<Task, "id">,
  change: Partial<(typeof TASKS)[number]>,
): Promise<void> {
  const { revision, title, details, done_when } = await now(ws, task);
  const text = (it: Task["title"] | null) =>
    it === null || it === "purged" ? "" : it.text;
  await ws.call("tasks.edit", {
    task_id: task.id,
    revision,
    title: text(title),
    details: text(details),
    done_when: text(done_when),
    ...change,
  });
}

test("check_whole: nothing can be confirmed before the end of it was on the screen", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  const it = await planned(ws);
  const { page } = ws;
  await it.fromTop.click();
  await it.is("open_tasks");
  await expect(it.news).toContainText("3 tasks are open.");
  await expect(lastWords(it, "Show refunds that failed")).not.toBeInViewport();
  const confirm = it.bar.getByRole("button", { name: "Confirm 3 tasks" });

  // Nobody has moved the page. There is no such button for the mouse, and no key
  // that does it.
  await expect(it.readOn).toBeVisible();
  await expect(confirm).toHaveCount(0);
  await expect(it.start).toHaveCount(0);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Meta+Enter");
  await it.bar.getByRole("button").evaluateAll((all) =>
    // From the last to the first, so that none of them has the keyboard in the end.
    all.reverse().map((each) => (each as HTMLElement).focus()),
  );
  await expect(confirm).toHaveCount(0);
  await it.is("open_tasks");
  expect(await violations(page)).toEqual([]);

  // Reading leads to it. It comes with the end of the last one.
  for (let clicks = 0; await it.readOn.isVisible(); clicks++) {
    expect(clicks).toBeLessThan(12);
    await expect(confirm).toHaveCount(0);
    await it.readOn.click();
    await page.evaluate(async () => {
      for (let frames = 0; frames < 5; frames++)
        await new Promise(requestAnimationFrame);
    });
  }
  await expect(lastWords(it, "Show refunds that failed")).toBeInViewport();
  await expect(confirm).toHaveAttribute("data-ready");
  await confirm.click();

  // What was confirmed is not to be read a second time. The rest of it is.
  await it.is("ready");
  const text = await it.text();
  for (const { title } of TASKS) expect(text).toContain(title);
  expect(await it.runs()).toEqual([]);
});

test("check_one_page: twelve tasks are there in full, in a narrow pane and in a wide one", async ({
  ws,
}) => {
  const it = await Handoff.open(ws);
  const titles = Array.from({ length: 12 }, (_, at) => `Step ${at + 1} of it`);
  const wide = "a/very/long/path/without/a/single/space/".repeat(4);
  for (const title of titles)
    await addTask(ws, it.project, it.session, {
      title,
      details: `First of ${title}.\n${wide}\nLast of ${title}.`,
      done_when: `${title} is there.`,
    });
  await toSize(ws, 1440, 900);
  await toCheck(it, 12);
  const room = () =>
    it.at.evaluate((at) => at.closest(".plan")?.clientWidth ?? 0);
  // The rest of the window is as wide as it is, so the pane gets what it is to be.
  const around = 1440 - (await room());
  for (const width of [560, 1000]) {
    await toSize(ws, around + width, 900);
    await expect.poll(room).toBeGreaterThan(width - 20);
    expect(await room()).toBeLessThanOrEqual(width);
    // As somebody has it read out, in their order and with nothing left out.
    const read = await it.at.ariaSnapshot();
    const at = titles.map((title) => read.indexOf(`Last of ${title}.`));
    expect(at.every((place) => place > 0)).toBe(true);
    expect([...at].sort((a, b) => a - b)).toEqual(at);
    // Nothing is cut off, at the side or below.
    const cut = await tasksOn(it).evaluateAll((all) =>
      all
        .flatMap((each) => [each, ...each.querySelectorAll("*")])
        .filter(
          (part) =>
            !part.classList.contains("unseen") &&
            getComputedStyle(part).overflow !== "visible" &&
            (part.scrollWidth > part.clientWidth + 1 ||
              part.scrollHeight > part.clientHeight + 1),
        )
        .map(({ className }) => className),
    );
    expect(cut).toEqual([]);
    const side = await it.at.evaluate((at) => {
      const plan = at.closest(".plan") as HTMLElement;
      return plan.scrollWidth - plan.clientWidth;
    });
    expect(side).toBeLessThanOrEqual(0);
    // Every button is about one of them, or about what comes next.
    const buttons = await it.at
      .getByRole("button")
      .evaluateAll((all) =>
        all.map((each) => each.getAttribute("aria-label") ?? each.textContent),
      );
    expect(
      buttons.filter((name) => /^Not this time: #/.test(name ?? "")),
    ).toHaveLength(12);
    expect(buttons.join(" ")).not.toMatch(/\ball\b|keep/i);
  }
});

test("check_left_out: what is left out stays on the list, and who comes after it says so", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const other = await it.another("Receipts", "Print the amount.");
  const { project, session } = it;
  const done = await addTask(ws, project, session, "Read the refund rules");
  const { revision } = await now(ws, done);
  await ws.call("tasks.mark_done", { task_id: done.id, revision });
  const first = await addTask(ws, project, session, "Add the button");
  const away = await addTask(ws, project, session, "Choose a printer");
  const none = await addTask(ws, project, session, "Ask the bank");
  // Only an agent can bring a title with something hidden in it.
  await suggest(ws, { session_id: session }, "Then this.", {
    title: "Send the \u202erefund",
    details: "Once.",
  });
  const last = await accept(ws, project);
  await ws.call("tasks.set_deps", {
    task_id: last.id,
    after: [done, first, away, none].map(({ id }) => id),
  });
  for (const [task, to_session] of [
    [away, other.session],
    [none, null],
  ] as const)
    await ws.call("tasks.move", {
      task_id: task.id,
      revision: (await now(ws, task)).revision,
      from_session: session,
      to_session,
    });
  await suggest(ws, { session_id: session }, "This.", { title: "Test it" });
  await toCheck(it, 2);

  // Exactly those of this plan, by whom they are, and what isn't part of it.
  await expect(tasksOn(it).nth(0)).toContainText("Add the button");
  await expect(tasksOn(it).nth(1)).toContainText("Send the <U+202E>refund");
  await expect(tasksOn(it).nth(0)).toContainText("Added by you.");
  await expect(tasksOn(it).nth(1)).toContainText(/Suggested by .Margo. in /);
  await expect(it.at).toContainText(
    "1 suggestion in the plan waits for you, and is not in it.",
  );
  await expect(it.at).toContainText(
    "The project also has 1 task in other sessions and 1 task in no session. They are not in it.",
  );
  const row = taskOn(it, "Send the");
  await expect(row).toContainText(
    "It comes after #3, which is in another plan.",
  );
  await expect(row).toContainText("It comes after #4, which is in no plan.");
  // One that is done is nothing to look out for, and one that is in it neither.
  await expect(row).not.toContainText("after #1");
  await expect(row).not.toContainText("after #2");

  // One is left out, by its own button, and the other one says what that means.
  await it.button("Not this time: #2").click();
  await expect(tasksOn(it)).toHaveCount(1);
  await expect(row).toContainText("It comes after #2, which is left out.");
  // There was no build before this, so none of them is newer than the others.
  await expect(row.locator(".handoff-mark")).toHaveCount(0);
  await it.readTasks();
  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  // All of them: then there is nothing to confirm.
  await it.button("Not this time: #5").click();
  await expect(it.news).toContainText("You have left out all of them");
  await expect(it.bar.getByRole("button", { name: /^Confirm/ })).toHaveCount(0);
  await it.button("Include it: #5").click();
  await it.button("Include it: #2").click();
  await expect(tasksOn(it)).toHaveCount(2);
  await expect(row).not.toContainText("which is left out");
  await it.button("Not this time: #2").click();

  const run = await it.confirmAndStart(1);
  const { text } = await it.given(run);
  expect(text).toContain("Send the <U+202E>refund");
  for (const title of ["Add the button", "Choose a printer", "Ask the bank"])
    expect(text).not.toContain(title);
  await becomes(ws, last.id, { state: "asked" });
  for (const each of [first, away, none])
    expect(await now(ws, each)).toMatchObject({ state: "open" });

  // The next one: what this one was asked for is not known to be done.
  await ws.call("tasks.set_deps", { task_id: first.id, after: [] });
  const next = await addTask(ws, project, session, "Tell the shop");
  await ws.call("tasks.set_deps", { task_id: next.id, after: [last.id] });
  await it.button("Back to the plan").click();
  await it.fromPlan.click();
  await expect(taskOn(it, "Tell the shop")).toContainText(
    "It comes after #5, which was asked for before, and nobody has marked it done.",
  );
  await expect(taskOn(it, "Tell the shop")).toContainText("New");
});

test("check_two_clients: what somebody else changes is not confirmed unread", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  await toCheck(it, 3);
  const [first, second, third] = (
    await ws.call("tasks.list", { project_id: it.project, scope: "all" })
  ).tasks as [Task, Task, Task];
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");

  // While it is looked at: the page says which one, and only that is to be read.
  await edit(ws, second, { details: "Something else." });
  await expect(it.news).toContainText("Something is different now.");
  await expect(it.news).toContainText(
    /The task #2 ".Send the refund." has changed\./,
  );
  await expect(tasksOn(it).nth(1)).toContainText("Something else.");
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await expect(unread(it)).toHaveCount(0);

  // Two at once. That counts from what the user has read by now.
  const news = await holdBack(ws.goober, "tasks.review");
  await edit(ws, third, { title: "Show all refunds" });
  await news.isHeld();
  const { revision } = await now(ws, first);
  await ws.call("tasks.drop", { task_id: first.id, revision });
  await news.isHeld(2);
  await news.letThrough();
  await expect(it.news).toContainText(
    /The task #3 ".Show all refunds." has changed\./,
  );
  await expect(it.news).toContainText(
    /The task #1 ".Add a refund button." isn't part of this any more\./,
  );
  await it.readTasks();
  await expect(it.confirm(2)).toHaveAttribute("data-ready");
  expect(await it.runs()).toEqual([]);

  const run = await it.confirmAndStart(2);
  const { text } = await it.given(run);
  expect(text).toContain("Something else.");
  expect(text).toContain("Show all refunds");
  expect(text).not.toContain("Add a refund button");
});

test("check_too_late: a click on Confirm that comes after a change confirms nothing", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  const other = await it.another("Receipts", "Print the amount.");
  await toCheck(it, 3);
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  const [, second] = (
    await ws.call("tasks.list", { project_id: it.project, scope: "all" })
  ).tasks as Task[];

  // The page doesn't hear of anything, as when both happen at the same moment.
  await deafen(ws);
  const { id: task_id, revision } = await now(ws, second as Task);
  await ws.call("tasks.move", {
    task_id,
    revision,
    from_session: it.session,
    to_session: other.session,
  });
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await it.confirm(3).click();
  await expect(it.news).toContainText("Nothing was confirmed.");
  await expect(it.news).toContainText(
    /The task #2 ".Send the refund." isn't part of this any more\./,
  );
  await it.is("open_tasks");
  // The others say the same, so there is nothing to read again.
  await expect(tasksOn(it)).toHaveCount(2);
  await expect(unread(it)).toHaveCount(0);
  await expect(it.confirm(2)).toHaveAttribute("data-ready");
  expect(await it.runs()).toEqual([]);
  await it.confirm(2).click();
  await it.is("ready");
  expect(await it.text()).not.toContain("Send the refund");

  // The same for Start. Then the tasks come first again.
  await it.readAll();
  await expect(it.start).toHaveAttribute("data-ready");
  const [first] = (
    await ws.call("tasks.list", { project_id: it.project, scope: "all" })
  ).tasks as Task[];
  await edit(ws, first as Task, { title: "Look up the payment twice" });
  await it.start.click();
  await it.is("open_tasks");
  await expect(it.news).toContainText("Nothing was started.");
  await expect(it.news).toContainText(/The task #1 .+ has changed\./);
  expect(await it.runs()).toEqual([]);
  await it.readTasks();
  await it.confirmAndStart(2);
  await it.is("started");
});

test("check_branch: another branch is told after another look at the tasks as well", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  await toCheck(it, 3);
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await it.confirm(3).click();
  await it.is("ready");
  await expect(it.fact("Branch")).toHaveText("main");
  // Somebody comes back to it after a while.
  await git(it.folder, "switch", "-q", "-c", "other");
  await addTask(ws, it.project, it.session, "Tell the shop");
  await it.is("open_tasks");
  await expect(it.news).toContainText(/The task #4 .+ is new\./);
  await it.readTasks();
  await expect(it.confirm(4)).toHaveAttribute("data-ready");
  await it.confirm(4).click();
  await it.is("ready");
  await expect(it.news).toContainText("Something is different now.");
  await expect(it.news).toContainText("other");
  await expect(it.fact("Branch")).toContainText("Changed");
  // That there is another task is what they have just confirmed.
  await expect(it.fact("Tasks")).not.toContainText("Changed");
});

test("check_engine_new: after the engine was away the same tasks can be confirmed at once", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  await toCheck(it, 3);
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  // Whatever it knew of the check is gone with it, so the page asks for another.
  const calls = await countCalls(ws.goober, "tasks.review");
  await ws.goober.stopEngine();
  await expect.poll(calls, { timeout: 120_000 }).toBeGreaterThan(0);
  await expect(it.confirm(3)).toHaveAttribute("data-ready", {
    timeout: 120_000,
  });
  await expect(unread(it)).toHaveCount(0);
  await expect(it.news).toContainText("3 tasks are open.");
  await it.confirm(3).click();
  await it.is("ready");

  // The yes to them goes with the engine as well. It takes one more click.
  await ws.goober.stopEngine();
  await expect(it.news).toContainText(
    "Goober had to look at them once more, and they are the same. Confirm them again.",
    { timeout: 120_000 },
  );
  await expect(unread(it)).toHaveCount(0);
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await it.confirm(3).click();
  await it.is("ready");
  expect(await it.runs()).toEqual([]);
});

test("check_quit: after the app was quit nothing counts as read or confirmed", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  await toCheck(it, 3);
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await it.confirm(3).click();
  await it.is("ready");

  // The page still has what they said, and the engine knows of no yes any more.
  await ws.restart();
  await toSize(ws, 1440, 900);
  await toCheck(it, 3);
  await it.is("open_tasks");
  await expect(it.readOn).toBeVisible();
  await expect(it.confirm(3)).toHaveCount(0);
  await expect(it.news).toContainText("3 tasks are open.");
  await it.confirmAndStart(3);
});

test("check_over: a check that ran out says that the tasks are the same", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  await addTask(ws, it.project, it.session, "Send the refund");
  await toCheck(it, 1);
  await it.readTasks();
  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  // The page doesn't hear that there is another engine, which knows of no check.
  await deafen(ws);
  await ws.goober.stopEngine();
  const isBack = () =>
    ws.page.evaluate(async () => {
      const answer = await window.goober.invoke("engine.ping");
      return "result" in answer;
    });
  await expect.poll(isBack, { timeout: 120_000 }).toBe(true);
  await it.confirm(1).click();
  await expect(it.news).toContainText("Nothing was confirmed.");
  await expect(it.news).toContainText(
    "Goober had to look at it once more, and it is the same. Confirm it again.",
  );
  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  await it.confirm(1).click();
  await it.is("ready");
});

test("check_two_sessions: what is confirmed in one starts nothing in another", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const other = await it.another("Receipts", "Print the amount.");
  const ours = await addTask(ws, it.project, it.session, "Send the refund");
  const theirs = await addTask(ws, it.project, other.session, "Print it");
  for (const each of [it, other]) {
    await toCheck(each, 1);
    await each.readTasks();
    await expect(each.confirm(1)).toHaveAttribute("data-ready");
    await each.confirm(1).click();
    await each.is("ready");
  }

  // Somebody mixes them up. The engine says no, and nothing is lost by it.
  const { project: project_id, session: session_id } = it;
  const place = { project_id, session_id, tool: "claude" };
  const { review_id } = await ws.call("tasks.review", place);
  const made = await ws.call("tasks.confirm", {
    review_id,
    items_seen: [ours.id],
  });
  expect(made).toMatchObject({ outcome: "confirmed" });
  const mixed = ws.call("handoff.preview", {
    session_id: other.session,
    tool: "claude",
    tasks: {
      kind: "confirmed",
      confirmation_id: (made as { confirmation_id: string }).confirmation_id,
    },
  });
  await expect(mixed).rejects.toThrow(/confirmation_other_session/);

  // The first one is as it was left: it starts what was confirmed there.
  await other.readAll();
  await other.start.click();
  await other.is("started");
  const { text } = await other.given(await other.run());
  expect(text).toContain("Print it");
  expect(text).not.toContain("Send the refund");
  await becomes(ws, theirs.id, { state: "asked" });
  expect(await now(ws, ours)).toMatchObject({ state: "open" });
  expect(await it.runs()).toHaveLength(1);
});

test("check_other_tool: another tool needs a yes of its own, and the page says why", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws, { tools: ["claude", "codex"] });
  await addTask(ws, it.project, it.session, "Send the refund");
  await toCheck(it, 1);
  await it.readTasks();
  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  await it.confirm(1).click();
  await it.is("ready");
  await it.at.getByLabel("Codex").check();
  await it.is("open_tasks");
  await expect(it.news).toContainText(
    "You confirmed it for Claude Code. Confirm it once more for Codex.",
  );
  const run = await it.confirmAndStart(1);
  expect(run.tool).toBe("codex");
  expect((await it.given(run)).text).toContain("Send the refund");
});

test("check_no_tool: that there is none is said before anybody reads all of it", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws, { tools: [] });
  await addTask(ws, it.project, it.session, "Send the refund");
  await it.show("plan");
  await it.fromPlan.click();
  await it.is("open_tasks");
  await expect(it.news).toContainText(
    "There is no coding tool on this Mac that Goober can start.",
  );
  await expect(
    it.bar.getByRole("link", { name: "Get a coding tool" }),
  ).toBeVisible();
  await expect(it.confirm(1)).toHaveCount(0);

  // One that is too old is known only from the text that it would get. The tasks
  // are still what it is about, and confirmed is confirmed.
  await it.installed.install("claude", { version: "0.1.0 (Claude Code)" });
  await it.button("Look again").click();
  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  await it.confirm(1).click();
  await it.is("refused");
  await expect(it.news).toContainText(
    "This version of Claude Code is too old for Goober.",
  );
  await expect(it.fact("Tasks")).toContainText("1 task");
  await expect(it.at).toContainText("None. It gets only the tasks");
  await it.installed.install("claude", { version: "2.1.348 (Claude Code)" });
  await it.button("Look again").click();
  await it.isReady();
  expect(await it.text()).toContain("Send the refund");
});

test("check_not_started: when the tool can't be started the tasks stay open, and it says so", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await planned(ws);
  await toCheck(it, 3);
  await it.readTasks();
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  await it.confirm(3).click();
  await it.readAll();
  // It goes at the last moment.
  await it.installed.remove(it.installed.place("claude"));
  await it.start.click();
  await expect(it.news).toContainText("Nothing was started.");
  await expect(it.news).toContainText(
    "Goober doesn't find Claude Code on this Mac.",
  );
  expect(await it.runs()).toEqual([]);
  const { tasks } = await ws.call("tasks.list", {
    project_id: it.project,
    scope: "all",
  });
  expect(tasks.map(({ state }) => state)).toEqual(["open", "open", "open"]);

  // It is there again. Nothing was used up, so there is nothing to confirm again.
  await it.installed.install("claude");
  await it.button("Look again").click();
  await it.isReady();
  await it.start.click();
  await it.is("started");
  const { text } = await it.given(await it.run());
  expect(text).toContain("Send the refund");
});

test("check_decisions: open ones are named and lead to where they were asked, and keep nothing from starting", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  await addTask(ws, it.project, it.session, "Send the refund");
  await askDecision(ws, it.session, "Which bank?");
  await toCheck(it, 1);
  const open = it.at.getByRole("region", { name: "1 decision is still open." });
  await expect(open).toContainText(
    "Claude Code is told to ask you and not to choose.",
  );
  await open.getByRole("button", { name: "Which bank?" }).click();
  await expect(it.message("Which bank?").last()).toBeInViewport();
  await it.fromTop.click();
  const run = await it.confirmAndStart(1);
  expect((await it.given(run)).text).toContain("Which bank?");
});

test("check_marks: what was written after reading files says so, before and after it is confirmed", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  await ws.call("project.set_agent_reading", { id: it.project, on: true });
  await addTask(ws, it.project, it.session, "Mine");
  const say = async (...replies: object[]) => {
    await ws.script(replies);
    await ws.call("session.send_message", {
      session_id: it.session,
      text: "@margo Look.",
    });
    await ws.quiet(it.session);
  };
  const look = {
    asks: [{ tool: "list_files", arguments: { path: "" } }],
  };
  await say(look, { text: [`That.\n\n${listed({ title: "Sow peas" })}`] });
  await say(look, { text: [asking("Which bed?", "- Left", "- Right")] });
  await accept(ws, it.project);

  await toCheck(it, 2);
  const MARK = "Written after reading files.";
  await expect(taskOn(it, "Sow peas")).toContainText(MARK);
  await expect(taskOn(it, "Mine")).not.toContainText(MARK);
  const open = it.at.getByRole("region", { name: "1 decision is still open." });
  await expect(open).toContainText(MARK);
  // No number decides anything here.
  await it.heading.focus();
  await page.keyboard.press("1");
  await expect(open).toBeVisible();

  await it.readTasks();
  await expect(it.confirm(2)).toHaveAttribute("data-ready");
  await it.confirm(2).click();
  await it.is("ready");
  await expect(it.at).toContainText(
    '#2 and "Which bed?" were written after reading files.',
  );
  expect(await violations(page)).toEqual([]);

  // An agent writes it anew. It is marked all the same.
  const at = { session_id: it.session, thread_id: null };
  const { micro_usd } = await ws.call("tasks.check.preview", at);
  await ws.script([
    { text: ["TASKS:\n- replace #2 | Sow beans | Two rows | done when: \n"] },
  ]);
  await ws.call("tasks.check", { ...at, shown_micro_usd: micro_usd });
  await accept(ws, it.project);
  // What was confirmed isn't what there is, so the tasks come first again.
  await it.is("open_tasks");
  await expect(it.news).toContainText("Something is different now.");
  await expect(it.news).toContainText(/The task #2 .+ has changed\./);
  const anew = taskOn(it, "Sow beans");
  await expect(anew).toContainText(MARK);
  await expect(anew.locator(".handoff-mark")).toHaveText("Changed");

  // Both can be seen, the one that the tool would get and the one before it. Only
  // the first is to be read, and nothing can be written here.
  const before = anew.getByRole("button", { name: "What it said before" });
  await expect(anew).not.toContainText("Sow peas");
  await expect(
    taskOn(it, "Mine").getByRole("button", { name: "What it said before" }),
  ).toHaveCount(0);
  await it.readTasks();
  await expect(it.confirm(2)).toHaveAttribute("data-ready");
  await before.click();
  await expect(before).toHaveAttribute("aria-expanded", "true");
  await expect(anew.locator(".task-versions > li")).toHaveCount(1);
  await expect(anew.locator(".task-versions")).toContainText("Sow peas");
  await expect(anew).toContainText("Two rows");
  await expect(anew.getByRole("button", { name: /Write|Edit/ })).toHaveCount(0);
  await expect(unread(it)).toHaveCount(0);
  await expect(it.confirm(2)).toHaveAttribute("data-ready");
  expect(await violations(page)).toEqual([]);
});

test("check_no_accident: only a click that was meant for Confirm confirms, and one for Start starts", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  await addTask(ws, it.project, it.session, "Send the refund");
  const desk = new Desk(ws, it.project, it.session);
  await toCheck(it, 1);
  // Beside the conversation, so that there is a line between them.
  await desk.arrange(
    splitOf(
      "row",
      paneOf(tabOf("session", it.session)),
      paneOf(tabOf("plan", it.session)),
    ),
  );
  await expect(page.locator(".work-divider")).toHaveCount(1);
  const calls = await countCalls(ws.goober, "tasks.confirm", "handoff.confirm");
  // Whether the window is really in front is up to whoever sits at this Mac.
  const focus = (isInFront: boolean) =>
    page.evaluate((isInFront) => {
      document.hasFocus = () => isInFront;
      window.dispatchEvent(new Event(isInFront ? "focus" : "blur"));
    }, isInFront);
  const click = (button: ReturnType<Handoff["confirm"]>) =>
    button.evaluate((it: HTMLElement) => it.click());

  /** It is where it was for long enough, once the page has noticed that it moved. */
  const staysThere = (button: ReturnType<Handoff["confirm"]>) =>
    expect(async () => {
      await page.clock.runFor(1_000);
      await expect(button).toHaveAttribute("data-ready", { timeout: 500 });
    }).toPass({ timeout: 60_000 });

  /** Everything that must do nothing, with the button that is there. */
  const tryAll = async (
    button: ReturnType<Handoff["confirm"]>,
    done: string,
  ) => {
    await expect(button).toHaveAttribute("data-ready");
    const before = await calls();
    // The window is behind another one.
    await focus(false);
    await expect(button).not.toHaveAttribute("data-ready");
    await click(button);
    await expect(page.locator(".unseen[role=status]")).toHaveText(
      `That was too soon to count, so nothing was ${done}. Press it again.`,
    );
    await focus(true);
    // It is in another place than a moment ago.
    await expect(button).toHaveAttribute("data-ready");
    await page.clock.pauseAt(
      new Date(await page.evaluate(() => Date.now() + 60_000)),
    );
    await toSize(ws, 1300, 800);
    await expect(button).not.toHaveAttribute("data-ready");
    await button.click();
    // The line between two panes is being moved.
    const line = page.locator(".work-divider");
    const box = await line.boundingBox();
    if (box === null) throw new Error("there is no line");
    await button.focus();
    await staysThere(button);
    await page.mouse.move(box.x + box.width / 2, box.y + 200);
    await page.mouse.down();
    await page.mouse.move(box.x - 60, box.y + 200, { steps: 4 });
    await expect(button).not.toHaveAttribute("data-ready");
    await page.keyboard.press("Enter");
    await click(button);
    await page.mouse.up();
    // The second half of a double click.
    await staysThere(button);
    await button.hover();
    await page.mouse.down({ clickCount: 2 });
    await page.mouse.up({ clickCount: 2 });
    // Once the page has noticed that it moved again, "ready" is about this place.
    await toSize(ws, 1440, 900);
    await expect(button).not.toHaveAttribute("data-ready");
    await page.clock.resume();
    expect(await calls()).toBe(before);
  };

  await page.clock.install();
  await it.readTasks();
  await tryAll(it.confirm(1), "confirmed");
  // Behind another tab there is none. When it is back, it is new again.
  await desk.press("Meta+t");
  await expect(it.confirm(1)).toHaveCount(0);
  await desk.tab("Plan").click();
  expect(await calls()).toBe(0);

  await expect(it.confirm(1)).toHaveAttribute("data-ready");
  await it.confirm(1).click();
  await it.is("ready");
  expect(await calls()).toBe(1);
  await it.readAll();
  await tryAll(it.start, "started");
  expect(await it.runs()).toEqual([]);
  await expect(it.start).toHaveAttribute("data-ready");
  await it.start.click();
  await it.is("started");
  expect(await calls()).toBe(2);
});

test("check_space: Space reads on, and does what it always does on a button", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  const it = await planned(ws);
  const { page } = ws;
  await toCheck(it, 3);
  await it.is("open_tasks");
  await expect(page.locator("[data-tour-part=task-verify]")).toHaveCount(1);
  const at = () => it.at.evaluate((at) => at.closest(".plan")?.scrollTop ?? 0);
  // On one of the buttons it presses that.
  await it.button("Not this time: #1").focus();
  await page.keyboard.press("Space");
  await expect(tasksOn(it)).toHaveCount(2);
  // The button is gone. The keyboard is at the next task, and the next key at that
  // one's button. Another Return in between leaves nothing else out.
  await expect(taskOn(it, "Send the refund")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(tasksOn(it)).toHaveCount(2);
  await page.keyboard.press("Tab");
  await expect(it.button("Not this time: #2")).toBeFocused();
  await it.button("Include it: #1").focus();
  await page.keyboard.press("Space");
  await expect(tasksOn(it)).toHaveCount(3);
  await expect(taskOn(it, "Add a refund button")).toBeFocused();

  // Anywhere else in the page it goes on, by as much as the button does. The browser
  // has a step of its own for this key, and that one goes past what is behind the bar.
  await it.heading.focus();
  await page.keyboard.press("Space");
  await expect.poll(at).toBeGreaterThan(0);
  const step = await at();
  const toTop = () =>
    it.at.evaluate((at) => at.closest(".plan")?.scrollTo(0, 0));
  await toTop();
  await it.readOn.click();
  await expect.poll(at).toBe(step);
  // After a click into the text it is the same.
  await toTop();
  await it.at.getByText("In this order, with every word").click();
  await page.keyboard.press("Space");
  await expect.poll(at).toBe(step);

  // However fast it is pressed, nothing goes by that wasn't on the screen: all of
  // these come before the page can have noticed what is in view.
  const places = await it.at.evaluate((at) => {
    const page = at.closest(".plan");
    const next = page?.querySelector("[data-unread]");
    if (!page || !next) return [];
    const place = () =>
      next.getBoundingClientRect().bottom - page.getBoundingClientRect().top;
    const press = () => {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: " ", bubbles: true }),
      );
      return place();
    };
    return [place(), ...Array.from({ length: 8 }, press)];
  });
  expect(places.at(-1)).toBeLessThan(places[0] ?? 0);
  expect(Math.min(...places)).toBeGreaterThanOrEqual(0);

  // To the end of all of them, with this key alone.
  await expect(async () => {
    if (await it.readOn.isVisible()) await page.keyboard.press("Space");
    await expect(it.confirm(3)).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 60_000 });
  // At the end it doesn't confirm.
  await expect(it.confirm(3)).toHaveAttribute("data-ready");
  for (let more = 0; more < 3; more++) await page.keyboard.press("Space");
  await it.is("open_tasks");
  expect(await it.runs()).toEqual([]);
});

test("check_no_tasks: without any there is nothing to confirm, and the build says so later", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  // From the conversation, which nobody has called ready for anything, and from a
  // plan with an empty list.
  await it.fromTop.click();
  await it.isReady();
  await it.button("Back to the plan").click();
  await expect(new Plan(ws.page).tasks).toHaveCount(0);
  await it.fromPlan.click();
  await it.isReady();
  await expect(tasksOn(it)).toHaveCount(0);
  await expect(it.bar.getByRole("button", { name: /^Confirm/ })).toHaveCount(0);
  await it.start.click();
  await it.is("started");
  await it.button("Back to the plan").click();
  await ws.page
    .getByRole("region", { name: /^Handed off/ })
    .getByRole("link")
    .click();
  await expect(ws.page.locator(".handoff-again")).toContainText(
    "It was started without a task list.",
  );
});

/** From now on this page hears nothing of what happens in the engine. */
async function deafen({ goober: { app } }: Workspace): Promise<void> {
  await app.evaluate(({ MessageChannelMain, webContents }) => {
    for (const each of webContents.getAllWebContents())
      each.send = () => undefined;
    const { port1 } = new MessageChannelMain();
    Object.getPrototypeOf(port1).postMessage = () => undefined;
  });
}
