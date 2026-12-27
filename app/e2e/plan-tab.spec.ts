// The tab with the plan of a session: how it is opened, what it covers, and that it
// moves nothing and asks for nothing. The tasks in it are in tasks.spec.ts.

import type { LayoutTab } from "@goober/protocol";
import { Desk, paneOf, tabOf } from "./desk.ts";
import { STAND_INS, TEST_ENGINE } from "./goober.ts";
import { addTask, Plan, suggest } from "./plan.ts";
import { chooseInMenu, countOn } from "./waiting.ts";
import { expect, test, toSize, violations } from "./workspace.ts";

const SESSION = "Payment step, Session";
const PLAN = "Payment step plan";

const tasks = (desk: Desk) => desk.page.getByRole("link", { name: /^Plan: / });

const newTab = async (desk: Desk) => {
  await desk.page.getByRole("button", { name: "New tab" }).first().click();
  await desk.menu.getByRole("menuitem", { name: "Plan" }).click();
};

test("plan_one_page: a session has one plan, and its parts are on one page", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await addTask(ws, desk.project, desk.session, "Add a table");
  await newTab(desk);
  await desk.shows(`${SESSION} [${PLAN}]`);
  // It is there already, so every way leads to the same one.
  await newTab(desk);
  await desk.tab(SESSION).click();
  await tasks(desk).click();
  await desk.shows(`${SESSION} [${PLAN}]`);
  await expect(page.getByRole("tabpanel", { name: PLAN })).toBeFocused();

  const plan = new Plan(page);
  await expect(plan.at.getByRole("heading")).toHaveText([PLAN, "Tasks 1"]);
  // It is to be read, and has nothing to choose a view with.
  await expect(plan.at.getByRole("tab")).toHaveCount(0);
  await expect(plan.at.getByRole("tablist")).toHaveCount(0);
  await expect(plan.at.locator("select, input[type=radio]")).toHaveCount(0);
  // What it leads to is one button.
  await expect(plan.at.getByRole("button", { name: /hand/i })).toHaveCount(1);
  expect(await violations(page)).toEqual([]);
});

test("plan_one_page: a part and a step that come later need nothing but to register", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await addTask(ws, desk.project, desk.session, "Add a table");
  await ws.goober.close();
  await ws.goober.launch({
    app: STAND_INS,
    engine: TEST_ENGINE,
    env: { SHELL: "/bin/zsh" },
  });
  await ws.goober.connected();
  await desk.show();
  const { page } = desk;
  await newTab(desk);
  const plan = new Plan(page);
  await expect(plan.at.getByRole("heading")).toHaveText([PLAN, "Tasks 1"]);
  type StandIns = { standIns: { addToPlan: () => void } };
  await page.evaluate(() =>
    (window as unknown as StandIns).standIns.addToPlan(),
  );
  await expect(plan.at.getByRole("heading")).toHaveText([
    PLAN,
    "Notes 2",
    "Tasks 1",
  ]);
  await expect(plan.at).toContainText(
    "This session's plan: 2 notes and 1 task.",
  );
  await expect(plan.at).toContainText(
    "The project also has 1 note in other sessions.",
  );

  // The same tab shows what the plan leads to, and there is one way back.
  const handOff = plan.at.getByRole("button", { name: /^Hand off to / });
  await handOff.click();
  await expect(plan.at.getByRole("heading").first()).toHaveText(
    /^Check what .+ gets$/,
  );
  await desk.shows(`${SESSION} [${PLAN}]`);
  await plan.at.getByRole("button", { name: "Back to the plan" }).click();
  await expect(plan.at.getByRole("heading").first()).toBeFocused();

  // It is about one plan, so it is not in the list of all of them.
  await plan.at.getByRole("button", { name: "Everything in" }).click();
  await expect(plan.at.getByRole("heading").first()).toHaveText(
    "Everything in checkout",
  );
  await expect(handOff).toHaveCount(0);
});

test("plan_scoped_to_session: only what is in this plan, and how much is elsewhere", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const desk = new Desk(ws, project, session);
  const { page } = desk;
  const receipts = await desk.another("Receipts");
  const taxes = await desk.another("Taxes");
  await addTask(ws, project, session, "Add a table");
  await addTask(ws, project, session, "Fill the table");
  await addTask(ws, project, receipts.session, "Print the receipt");
  await addTask(ws, project, taxes.session, "Round the tax");
  await addTask(ws, project, taxes.session, "Show the tax");
  await addTask(ws, project, undefined, "Buy milk");

  await desk.show();
  await tasks(desk).click();
  const plan = new Plan(page);
  await plan.shows("Add a table", "Fill the table");
  await expect(plan.at).toContainText(
    "This session's plan: 2 tasks. The project also has 3 tasks in other sessions, and 1 task in no session.",
  );
  for (const other of ["Print the receipt", "Round the tax", "Buy milk"])
    await expect(plan.at).not.toContainText(other);

  await receipts.show();
  await tasks(receipts).click();
  await plan.shows("Print the receipt");
  await expect(plan.at).toContainText(
    "This session's plan: 1 task. The project also has 4 tasks in other sessions, and 1 task in no session.",
  );
});

test("plan_entry_points_no_rearrange: every way there leaves the other panes alone", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await addTask(ws, desk.project, desk.session, "Add a table");
  await desk.terminalBy("Meta+d");
  await desk.shows(`[${SESSION}] | [Terminal 1]`);
  const before = await desk.settled();
  const without = (all: string) => all.replaceAll(/"active":"\w+"/g, "");
  const others = async () => {
    const { layout } = await desk.settled();
    const text = JSON.stringify(layout, (key, value) =>
      key === "tabs"
        ? (value as LayoutTab[]).filter(({ kind }) => kind !== "plan")
        : value,
    );
    return without(text);
  };
  const was = without(JSON.stringify(before.layout));

  // From the number of tasks, which opens it, and then only shows it.
  await desk.tab(SESSION).click();
  await tasks(desk).click();
  await desk.shows(`${SESSION} [${PLAN}] | [Terminal 1]`);
  expect(await others()).toBe(was);
  await desk.tab(SESSION).click();
  await tasks(desk).click();
  await desk.shows(`${SESSION} [${PLAN}] | [Terminal 1]`);
  expect(await others()).toBe(was);

  // From the menu of the other pane, and it stays where it is.
  await desk.tab(SESSION).click();
  await desk.tab("Terminal 1").click();
  await desk.rows.nth(1).getByRole("button", { name: "New tab" }).click();
  await desk.menu.getByRole("menuitem", { name: "Plan" }).click();
  await desk.shows(`${SESSION} [${PLAN}] | [Terminal 1]`);
  expect(await others()).toBe(was);

  // By its address, also when its tab was closed.
  await desk.tab(PLAN).click();
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}] | [Terminal 1]`);
  await ws.open("projects");
  await ws.open("projects", "session", desk.session, "plan");
  await expect.poll(() => desk.drawn()).toContain(`[${PLAN}]`);
  expect(await others()).toBe(was);
  expect(await desk.page.evaluate(() => location.hash)).toBe(
    `#/projects/session/${desk.session}/plan`,
  );
});

test("plan_never_amber: what waits is marked where it was asked", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
  await addTask(ws, desk.project, desk.session, "Add a table");
  await newTab(desk);
  await desk.shows(`${SESSION} [${PLAN}]`);
  await ws.call("session.send_message", {
    session_id: desk.session,
    text: "@margo Hello",
  });
  await desk.shows(`${SESSION}, waiting for you [${PLAN}]`);
  await expect(desk.tab(PLAN).locator(".tab-mark")).toHaveCount(0);
  await expect(desk.tab(PLAN).locator("[data-waiting]")).toHaveCount(0);
  await expect(page.locator(".plan [data-waiting]")).toHaveCount(0);
  await expect(desk.tab(SESSION).locator(".tab-mark")).toHaveCount(1);
  await desk.press("Meta+u");
  await desk.shows(`[${SESSION}, waiting for you] ${PLAN}`);
});

test("plan_never_amber: a question to decide on is marked at the conversation, and suggestions at no tab", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const desk = new Desk(ws, project, session);
  await desk.show();
  await newTab(desk);
  await desk.shows(`${SESSION} [${PLAN}]`);
  await suggest(ws, { session_id: session }, "Yes.", { title: "Paint it" });
  await expect(new Plan(desk.page).at).toContainText("Paint it");
  await desk.shows(`${SESSION} [${PLAN}]`);

  await ws.script([{ text: ["DECISION: Which color?\n- Red\n- Blue"] }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "@margo What now?",
  });
  await desk.shows(`${SESSION}, waiting for you [${PLAN}]`);
  await expect(desk.tab(PLAN).locator(".tab-mark")).toHaveCount(0);
});

test("plan_next: Command U leads from anywhere to the plan with suggestions, and they are never amber", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const desk = new Desk(ws, project, session);
  const { page } = desk;
  await suggest(ws, { session_id: session }, "Yes.", { title: "Paint it" });
  await ws.open("agents");
  await expect(countOn(page)).toHaveText("1 waiting");
  await expect(countOn(page).locator("[data-waiting]")).toHaveCount(0);
  const mark = page.locator(".tree-waiting");
  await expect(mark).toHaveCount(1);
  await expect(page.locator(".tree [data-waiting]")).toHaveCount(0);

  await desk.press("Meta+u");
  await desk.shows(`${SESSION} [${PLAN}]`);
  await expect(new Plan(page).at).toContainText("Paint it");
  // Back, and then once more to a plan that is open by now.
  await chooseInMenu(ws, "back");
  await expect(page.locator("h1")).toHaveText("Margo");
  await desk.press("Meta+u");
  await desk.shows(`${SESSION} [${PLAN}]`);
});

test("plan_name_safe: a name can't look like another kind of tab, or like a question", async ({
  ws,
}) => {
  const desk = await Desk.open(ws, "Codex needs you");
  const { page } = desk;
  await newTab(desk);
  await desk.shows("Codex needs you, Session [Codex needs you plan]");
  const icon = desk.tab("Codex needs you plan").locator(".kind-icon");
  const drawing = await icon.innerHTML();
  await expect(icon).toHaveAttribute("data-kind", "plan");

  // Without a title it is called by how it began, and that can be anything.
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Yes."] }]);
  const { id } = await ws.call("session.create", { project_id: desk.project });
  await ws.call("session.send_message", {
    session_id: id,
    text: "Pay\u{202e}nalp eht",
  });
  await ws.quiet(id);
  const other = new Desk(ws, desk.project, id);
  await other.show();
  await newTab(other);
  await other.shows("Pay<U+202E>nalp eht, Session [Pay<U+202E>nalp eht plan]");
  expect(await other.tabs.last().locator(".kind-icon").innerHTML()).toBe(
    drawing,
  );
  await expect(page.locator(".plan h2")).toHaveText("Pay<U+202E>nalp eht plan");
});

test("a closed session's plan can be read, and opened again to change it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await addTask(ws, desk.project, desk.session, "Add a table");
  await newTab(desk);
  await ws.call("session.close", { id: desk.session });
  const plan = new Plan(page);
  await expect(plan.at).toContainText("This session is closed.");
  await plan.shows("Add a table");
  expect(await violations(page)).toEqual([]);
  await plan.at
    .getByRole("button", { name: "Open the session to change this plan" })
    .click();
  await expect(plan.at).not.toContainText("This session is closed.");
  await expect
    .poll(
      async () => (await ws.call("session.get", { id: desk.session })).state,
    )
    .toBe("open");
});

test("a thread has no plan of its own, and what came up in it says so", async ({
  ws,
}) => {
  const { session, project } = await ws.answered();
  const desk = new Desk(ws, project, session);
  const { messages } = await ws.quiet(session);
  const thread = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  await desk.show();
  await desk.arrange(
    paneOf(tabOf("session", session), tabOf("thread", thread.id)),
  );
  await desk.tab("Refunds").click();
  await newTab(desk);
  await desk.shows(`${SESSION} Refunds, Thread [${PLAN}]`);
});

test("the page has one column that fits, in every pane it can be in", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await addTask(ws, desk.project, desk.session, "Add a table ".repeat(12));
  await addTask(ws, desk.project, desk.session, "x".repeat(200));
  await newTab(desk);
  const plan = new Plan(page);
  await expect(plan.tasks).toHaveCount(2);
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
    [860, 600],
    [480, 600],
  ] as const) {
    await toSize(ws, width, height);
    const [inner, outer] = await plan.at.evaluate((it) => [
      it.scrollWidth,
      it.clientWidth,
    ]);
    expect(inner).toBeLessThanOrEqual(outer as number);
  }
});
