// A plan for a coding tool that is open in the folder already: it gets the text itself,
// in place of a second one beside it. The tool is the stand-in of the engine's own
// tests, and says what it was started with. Nothing is typed into its terminal.

import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { CodingRun } from "@goober/protocol";
import { Desk } from "./desk.ts";
import { ANSWER, Handoff, LONG } from "./handoff.ts";
import { addTask } from "./plan.ts";
import { finishes, gotBy, nextOf } from "./reviews.ts";
import { Run, startRun } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const NEW = "Start another one";
const TYPED = "Anything you have typed in its terminal and not sent is lost.";
const IDLE = "Claude Code is open in this folder and has nothing to do.";

/** Reported until the engine has it: on a busy machine a report can come too late. */
const until = (run: Run, state: string, report: () => Promise<void>) =>
  expect(async () => {
    await report();
    await expect.poll(() => run.state(), { timeout: 2_000 }).toBe(state);
  }).toPass();
const works = (run: Run) => until(run, "working", () => run.works());
const isDone = (run: Run) => until(run, "done", () => finishes(run));

const buttons = (it: Handoff) => it.bar.getByRole("button");

/** All that the program was started with, and where. */
async function callOf(it: Handoff, run: Run) {
  const path = join(it.installed.home, "tools", run.terminal, "call");
  return JSON.parse(await readFile(path, "utf8")) as {
    argv: string[];
    cwd: string;
  };
}

/** One that the user has worked with, and that has nothing to do. */
async function openTool(ws: Workspace, it: Handoff): Promise<Run> {
  const run = await startRun(ws, it.project);
  await works(run);
  await isDone(run);
  return run;
}

async function startCodex(ws: Workspace, project_id: string): Promise<Run> {
  const params = { project_id, tool: "codex", cols: 80, rows: 24 };
  const outcome = await ws.goober.call("coding_run.start", params);
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  const { value } = outcome.result as { value: CodingRun };
  return new Run(ws, value).ready();
}

test("send_to_running_tool: one that has nothing to do gets it, after all of it was read", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws, { answer: LONG });
  const run = await openTool(ws, it);
  await it.fromTop.click();
  await it.is("ready");
  // Until then there is nothing to press but the way on.
  await expect(it.news).toContainText(IDLE);
  await expect(buttons(it)).toHaveText(["Read on"]);
  await it.readAll();
  await expect(buttons(it)).toHaveText([NEW, "Send to Claude Code"]);
  await expect(it.news).toHaveText(`${IDLE} ${TYPED}`);
  expect(await violations(ws.page)).toEqual([]);
  const shown = await it.text();
  await it.send.click();
  await it.hasStarted();

  // To the letter, in the conversation that there was, and there is still one of them.
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toBe(shown);
  expect((await callOf(it, next)).argv).toContain("--resume");
  expect(await it.runs()).toHaveLength(1);

  // Its tab is in front, and the plan says who has it.
  const desk = new Desk(ws, it.project, it.session);
  await expect(desk.terminal("Claude Code")).toBeVisible();
  await expect(it.atWork).toHaveCount(1);
  await expect(it.atWork).toContainText("Claude Code");
  await expect(
    ws.page.locator(".plan").getByRole("region", { name: /^Handed off/ }),
  ).toContainText("Claude Code, today at");
});

test("send_to_running_tool: one that was opened and never used gets it as its first words", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await startRun(ws, it.project);
  await it.fromTop.click();
  await it.isReady();
  await expect(it.news).toContainText(IDLE);
  await expect(buttons(it)).toHaveText([NEW, "Send to Claude Code"]);
  const shown = await it.text();
  await it.send.click();
  await it.hasStarted();
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toBe(shown);
  // There was nothing to go on with.
  expect((await callOf(it, next)).argv).not.toContain("--resume");
  expect(await it.runs()).toHaveLength(1);
});

test("send_to_running_tool: another one starts beside it, and that one hears nothing", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await openTool(ws, it);
  await it.fromTop.click();
  await it.isReady();
  await it.button(NEW).click();
  await it.hasStarted();
  await expect.poll(async () => (await it.runs()).length).toBe(2);
  const { terminal_id } = await ws.call("coding_run.get", { id: run.id });
  expect(terminal_id).toBe(run.terminal);
  expect(await run.state()).toBe("done");
});

test("send_to_running_tool: for one at work it waits, can be taken back, and goes by itself", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await startRun(ws, it.project);
  await works(run);
  await it.fromTop.click();
  await it.isReady();
  await expect(it.news).toHaveText(
    "Claude Code already works in this folder. This goes to it when it's done.",
  );
  const LATER = ["Show Claude Code", "Send when it's done"];
  await expect(buttons(it)).toHaveText(LATER);
  const shown = await it.text();
  await it.send.click();

  // All of it can be read while it waits, and it says why.
  await it.is("waits");
  await expect(it.heading).toHaveText("Waits for Claude Code");
  await expect(it.news).toHaveText(
    `Goes when Claude Code has finished.${TYPED}`,
  );
  expect(await it.text()).toBe(shown);
  await expect(buttons(it)).toHaveText(["Take it back", "Show Claude Code"]);
  expect(await violations(ws.page)).toEqual([]);

  // Back again, as it was.
  await it.button("Take it back").click();
  await it.isReady();
  await expect(buttons(it)).toHaveText(LATER);
  expect(await it.text()).toBe(shown);

  // The plan changes while it waits. It gets what the user saw.
  await it.send.click();
  await it.is("waits");
  await addTask(ws, it.project, it.session, "Write the receipt");
  await expect(it.news).toContainText(
    "Something in the plan has changed since. It gets the text as it is here.",
  );
  // The plan says it as well, without the page.
  await it.button("Back to the plan").click();
  await expect(it.atWork).toHaveText([
    "What you handed off goes when Claude Code has finished. See it",
  ]);
  // One at a time, so nothing else leads there.
  await expect(it.fromPlan).toHaveCount(0);
  await it.atWork.getByRole("button", { name: "See it" }).click();
  await it.is("waits");
  // Another message is picked. It takes nobody's place.
  await it.show();
  await it.message("Two clicks").hover();
  await it
    .message("Two clicks")
    .getByRole("button", { name: "Hand off from this message" })
    .click();
  await it.is("waits");
  await expect(it.news).toContainText(
    "The message you picked since then comes after this one.",
  );
  expect(await it.text()).toBe(shown);

  // Its turn is over, and nobody has to press anything.
  await finishes(run);
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toBe(shown);
  await it.hasStarted();
  await expect(it.atWork).toHaveCount(1);
  await expect(it.atWork).not.toContainText("What you handed off");
  // What comes next is another text, and not this one once more.
  await it.fromPlan.click();
  await it.is("open_tasks");
});

test("send_to_running_tool: nothing is sent over a question", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await startRun(ws, it.project);
  await works(run);
  await until(run, "needs_you", () => run.asks());
  await it.fromTop.click();
  await it.is("ready");
  await expect(it.news).toHaveText(
    "Claude Code is asking you something. Answer it first. Then you can hand this off.",
  );
  await expect(buttons(it)).toHaveText(["Show Claude Code"]);

  // It is answered, and the bar follows. Then it asks while a text waits.
  await until(run, "working", () => run.answered());
  await it.isReady();
  await it.send.click();
  await it.is("waits");
  await until(run, "needs_you", () => run.asks());
  await expect(it.news).toContainText("because Claude Code asks you something");
  await expect(buttons(it)).toHaveText(["Take it back", "Show Claude Code"]);
  await it.button("Show Claude Code").click();
  const desk = new Desk(ws, it.project, it.session);
  await expect(desk.terminal("Claude Code")).toBeVisible();
});

test("send_to_running_tool: broken off while it waits, and the user says when", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await startRun(ws, it.project);
  await works(run);
  await it.fromTop.click();
  await it.isReady();
  const shown = await it.text();
  await it.send.click();
  await it.is("waits");
  await until(run, "idle", () => run.fire("Interrupt"));
  await expect(it.news).toContainText("because Claude Code was interrupted");
  await it.button("Send it now").click();
  await it.hasStarted();
  expect(await gotBy(ws, await nextOf(ws, run))).toBe(shown);
});

test("send_to_running_tool: of several it is the one used last, by its name", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const titled = (run: Run, title: string) =>
    run.print(`\u{1b}]0;${title}\u{7}`);
  const first = await openTool(ws, it);
  const second = await openTool(ws, it);
  await titled(first, "Fix the cart");
  await titled(second, "Tidy the docs");
  await it.fromTop.click();
  await it.isReady();
  await expect(it.news).toContainText(
    /Several are open\. This goes to .?Tidy the docs.?\./,
  );
  // The other one is used, and is the last one now.
  await works(first);
  await isDone(first);
  await expect(it.news).toContainText(/This goes to .?Fix the cart.?\./);
  await it.isReady();
  // Until the window has heard that it is done, the button says "Send when it's done".
  // What goes that way opens no tab.
  await expect(it.send).toHaveText("Send to Claude Code");
  await it.send.click();
  await it.hasStarted();
  expect(await gotBy(ws, await nextOf(ws, first))).toContain(ANSWER);
  const { terminal_id } = await ws.call("coding_run.get", { id: second.id });
  expect(terminal_id).toBe(second.terminal);

  // Then it is the other one's turn. Its tab comes to the pane beside the plan, and
  // before the one that is shown there.
  const { tabs } = new Desk(ws, it.project, it.session);
  await expect(tabs).toHaveCount(3);
  const next = await nextOf(ws, first);
  await expect.poll(() => next.state()).toBe("working");
  await isDone(next);
  // It is on display, so that it is done is seen, which counts as a look at it.
  await expect.poll(() => next.state()).toBe("idle");
  await works(second);
  await isDone(second);
  await it.fromPlan.click();
  await it.isReady();
  await expect(it.news).toContainText(/This goes to .?Tidy the docs.?\./);
  await expect(buttons(it)).toHaveText([
    "Show Claude Code",
    NEW,
    "Send to Claude Code",
  ]);
  await it.send.click();
  await it.hasStarted();
  await nextOf(ws, second);
  await expect(tabs).toHaveCount(4);
  await expect(tabs.last()).toHaveAttribute("aria-selected", "true");
  await expect(tabs.nth(2)).toHaveAttribute("aria-selected", "false");
});

test("send_to_running_tool: only for the tool that was chosen, and only while it is there", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws, { tools: ["claude", "codex"] });
  const codex = await startCodex(ws, it.project);
  await it.fromTop.click();
  await it.tools.getByText("Claude Code").click();
  await expect(it.heading).toHaveText("Check what Claude Code gets");
  await it.is("ready");
  await expect(it.send).toHaveCount(0);
  // To that one nothing can be sent, and it says what to do.
  await it.tools.getByText("Codex").click();
  await expect(it.heading).toHaveText("Check what Codex gets");
  await expect(it.news).toContainText("End it in its tab, then hand off here.");
  await expect(it.send).toHaveCount(0);
  await expect(
    it.bar.getByRole("button", { name: "Show Codex" }),
  ).toBeVisible();
  await codex.ends();
  await it.isReady();
  await expect(buttons(it)).toHaveText(["Start Codex"]);
  await expect(it.news).toHaveText(/^Nothing has started yet\./);
});

test("send_to_running_tool: what waited comes back when Goober was gone, and says why", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const run = await startRun(ws, it.project);
  await works(run);
  await it.fromTop.click();
  await it.isReady();
  const shown = await it.text();
  await it.send.click();
  await it.is("waits");
  await it.button("Back to the plan").click();
  process.kill((await ws.goober.enginePid()) as number, "SIGKILL");
  const back = it.atWork.filter({
    hasText: "What you handed off wasn't sent.",
  });
  // The app starts another engine first.
  await expect(back).toHaveText(
    "What you handed off wasn't sent. Goober was restarted while it waited. Look at it again Dismiss",
    { timeout: 120_000 },
  );
  await back.getByRole("button", { name: "Look at it again" }).click();
  await it.isReady();
  await expect(it.news).toContainText("It wasn't sent.");
  expect(await it.text()).toBe(shown);
  await it.button("Back to the plan").click();
  await back.getByRole("button", { name: "Dismiss" }).click();
  await expect(back).toHaveCount(0);
});

test("send_to_running_tool: with the keys alone, and what it got before can be read", async ({
  ws,
}) => {
  await toSize(ws, 1440, 900);
  const it = await Handoff.open(ws);
  const { page } = ws;
  await it.fromTop.click();
  await it.isReady();
  await it.start.click();
  await it.hasStarted();
  const first = new Run(ws, await it.run());
  await first.ready();
  await works(first);
  await isDone(first);

  await it.says("Print the amount on the receipt.", "And the receipt?");
  await it.show();
  await it.fromTop.focus();
  await page.keyboard.press("Enter");
  await it.isReady();
  await it.send.focus();
  await page.keyboard.press("Shift+Tab");
  await expect(it.button(NEW)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(it.send).toBeFocused();
  await page.keyboard.press("Enter");
  await it.hasStarted();
  const next = await nextOf(ws, first);
  expect(await gotBy(ws, next)).toContain("Print the amount");

  // Two lines in the plan, and the last one first on the page of it.
  const lines = page
    .locator(".plan")
    .getByRole("region", { name: /^Handed off/ })
    .getByRole("listitem");
  await expect(lines).toHaveCount(2);
  await lines.first().getByRole("link").click();
  const asked = page.locator(".plan .handoff-again");
  await expect(page.locator(".plan-header")).toContainText(/Sent today at/);
  await expect(asked.locator(".handoff-text")).toHaveCount(1);
  await expect(asked.locator(".handoff-text")).toContainText(
    "Print the amount",
  );
  const before = page
    .locator(".plan")
    .getByRole("region", { name: "What it was asked for before" });
  await before.getByRole("button", { name: /^Started today at/ }).click();
  await expect(before.locator(".handoff-text")).toContainText(ANSWER);
  expect(await violations(page)).toEqual([]);
});
