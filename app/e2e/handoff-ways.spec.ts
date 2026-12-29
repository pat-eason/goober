// Where the text of a handoff comes from, and that it stays: from a thread, from
// something else than the conversation, and after the tab was closed.

import { Desk, sideBySide } from "./desk.ts";
import { STAND_INS, TEST_ENGINE } from "./goober.ts";
import { ANSWER, Handoff } from "./handoff.ts";
import { addTask, Plan } from "./plan.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** A thread of its session in which an agent has said this last. */
async function thread(it: Handoff, title: string, answer: string) {
  const { ws, session: session_id } = it;
  const { messages } = await ws.quiet(session_id);
  const { id } = await ws.call("thread.fork", {
    session_id,
    at_message_id: messages.at(-1)?.id as string,
    title,
  });
  await ws.script([{ text: [answer] }]);
  await ws.call("session.send_message", {
    session_id,
    thread_id: id,
    text: "@margo And how is it rounded?",
  });
  await ws.quiet(session_id, id);
  return id;
}

/** It names the tool once Goober has looked for one. */
const fromThread = ({ page }: Workspace) =>
  page
    .locator(".thread-actions")
    .getByRole("button", { name: /^Hand off to / });

test("handoff_from_thread: it begins with what was said there, and the plan of the session opens for it", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const id = await thread(it, "Rounding", "Round half a cent to even.");
  await sideBySide(ws, it.session, id);
  const desk = new Desk(ws, it.project, it.session);
  const { layout: before } = await desk.settled();
  await expect(fromThread(ws)).toBeVisible();
  expect(await violations(ws.page)).toEqual([]);
  await fromThread(ws).click();
  await it.isReady();
  // The thread is named, and it is the text from there and not from the session.
  await expect(it.at).toContainText(/This is what .Margo. said in .*Rounding/);
  expect(await it.text()).toContain("Round half a cent to even.");
  expect(await it.text()).not.toContain(ANSWER);
  // There is one tab more, and nothing else has moved.
  const { layout: after } = await desk.settled();
  const rows = (layout: unknown) =>
    [...JSON.stringify(layout).matchAll(/"kind":"(\w+)"/g)].map(
      ([, kind]) => kind,
    );
  expect(rows(after).filter((kind) => kind !== "plan")).toEqual(rows(before));
  expect(await it.runs()).toEqual([]);

  // The engine knows of the thread as well. Once that is put aside nothing starts
  // from it, and there is a way on.
  await ws.call("thread.park", { id });
  await it.start.click();
  await expect(it.news).toContainText(
    "The thread that this text came from is parked.",
  );
  await it.button("Go on without the thread").click();
  await it.isReady();
  expect(await it.text()).toContain("Round half a cent to even.");
  await it.start.click();
  await it.hasStarted();
  expect((await it.run()).session_id).toBe(it.session);
});

test("handoff_from_thread: with a text of the user's own, that stays and they are asked", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  await it.fromTop.click();
  await it.isReady();
  await it.write("My own words.");
  await it.isReady();
  const id = await thread(it, "Rounding", "Round half a cent to even.");
  await sideBySide(ws, it.session, id);
  await fromThread(ws).click();
  await it.is("ready");
  expect(await it.text()).toContain("My own words.");
  await it.button("Use the message instead").click();
  await expect(it.at).toContainText(/said in .*Rounding/);
  await it.is("ready");
  await expect.poll(() => it.text()).toContain("Round half a cent to even.");
});

test("handoff_closed: closing the tab asks nothing and loses nothing", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const desk = new Desk(ws, it.project, it.session);
  await addTask(ws, it.project, it.session, "Add a table");
  await it.show("plan");
  await expect(new Plan(it.page).tasks).toHaveCount(1);
  await it.fromPlan.click();
  await it.is("open_tasks");
  await it.button("Write it yourself").click();
  const field = it.at.getByRole("textbox", { name: "Background" });
  await field.fill("Half a sent");
  const list = () =>
    ws.call("tasks.list", { project_id: it.project, scope: "all" });
  const before = await list();

  await it.page.locator(".tab-close").click();
  await expect(desk.tab("Plan")).toHaveCount(0);
  await expect(desk.dialog).toHaveCount(0);
  expect(await list()).toEqual(before);
  expect(await it.runs()).toEqual([]);

  // The text is there, from another way as well, after the page was loaded again, and
  // after the app was quit.
  await it.fromTop.click();
  await expect(field).toHaveValue("Half a sent");
  for (const again of [() => it.page.reload(), () => ws.restart()]) {
    await again();
    await it.show("plan");
    await it.fromPlan.click();
    await expect(
      it.at.getByRole("textbox", { name: "Background" }),
    ).toHaveValue("Half a sent");
  }
});

test("handoff_source: what else there is to take the text from needs nothing but to register", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  await it.fromTop.click();
  await it.isReady();
  // There is nothing to choose, so nothing is said of a choice.
  // Of the page that there is now: the app starts again further down.
  const choice = () => it.at.getByRole("group", { name: "Taken from" });
  const from = (name: string) => choice().getByLabel(name);
  await expect(choice()).toHaveCount(0);

  await ws.goober.close();
  await ws.goober.launch({
    app: STAND_INS,
    engine: TEST_ENGINE,
    env: { SHELL: "/bin/zsh" },
  });
  await ws.goober.connected();
  type StandIns = { standIns: { addSource: (text: string) => void } };
  const register = () =>
    ws.page.evaluate(() =>
      (window as unknown as StandIns).standIns.addSource("From the note."),
    );
  await register();
  await it.show();
  await it.fromTop.click();
  await it.is("ready");
  await expect(choice().getByRole("radio")).toHaveCount(2);
  await expect(from("The conversation")).toBeChecked();
  expect(await violations(ws.page)).toEqual([]);

  // Choosing where alone changes nothing of what is sent.
  await from("A note").check();
  expect(await it.text()).toContain(ANSWER);
  await it.button("Take the note").click();
  await expect.poll(() => it.text()).toContain("From the note.");
  expect(await it.text()).not.toContain(ANSWER);

  // It is as it was after going back, and after the page was loaded again.
  await it.button("Back to the plan").click();
  await it.fromPlan.click();
  await expect(from("A note")).toBeChecked();
  await ws.page.reload();
  await register();
  await it.show("plan");
  await it.fromPlan.click();
  await expect(from("A note")).toBeChecked();
  await it.is("ready");
  await expect.poll(() => it.text()).toContain("From the note.");

  // And back to the conversation, which begins as it always does.
  await from("The conversation").check();
  await expect.poll(() => it.text()).toContain(ANSWER);
});
