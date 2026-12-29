// What comes with a slash at the beginning of a message: skills that go along with
// it, and what else can be done on the screen. The home folder is one of the test's
// own, and every skill in it was written here.

import { rename } from "node:fs/promises";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { Between } from "./between.ts";
import { onBranch, partOf, put, toggle } from "./drawer.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const field = (page: Page): Locator =>
  page.getByRole("textbox", { name: /^Message/ });
/** Those in the list at the field. The drawer has some of its own. */
const options = (page: Page): Locator =>
  page.locator(".mentions").getByRole("option");
const group = (page: Page, name: "Skills" | "Goober"): Locator =>
  page.getByRole("group", { name }).getByRole("option");
/** What is said about a skill before it is sent. */
const going = (page: Page): Locator => page.locator(".going");
const messages = (page: Page): Locator => page.locator("[data-message]");
/** The name of a skill in a message that was sent. */
const chip = (page: Page): Locator =>
  messages(page).getByRole("button", { name: /Show what the agents got/ });

const PLAN = `---
description: Turn an idea into steps
argument-hint: "<what it is about>"
allowed-tools: Bash
---

Plan this: $ARGUMENTS

Run !\`git log\` first.
`;

const home = (ws: Workspace, path: string, text: string): Promise<void> =>
  put(join(ws.goober.dir, "home"), path, text);

interface Talk {
  page: Page;
  session: string;
  folder: string;
}

/** A session of a project with two skills, and a user who has two of their own. */
async function talk(ws: Workspace): Promise<Talk> {
  const { margo, finch } = await ws.talk();
  const folder = await checkout(ws, "store");
  await put(folder, ".claude/skills/create-plan/SKILL.md", PLAN);
  await put(folder, ".agents/skills/explain/SKILL.md", "Explain it to us.\n");
  await home(ws, ".claude/skills/explain/SKILL.md", "Explain it to me.\n");
  await home(ws, ".codex/prompts/standup.md", "What I did: $1\n");
  const { id: channel_id } = await ws.call("channel.create", {
    name: "Store",
    agents: [margo, finch],
    lead: margo,
  });
  const { id: project_id } = await ws.call("project.create", {
    agent_reading: false,
    channel_id,
    name: "Store",
    workspace: { kind: "folder", path: folder },
  });
  const { id } = await ws.call("session.create", { project_id, title: "Pay" });
  await ws.open("projects", "session", id);
  await expect(field(ws.page)).toBeFocused();
  return { page: ws.page, session: id, folder };
}

const answer = (ws: Workspace, provider = "anthropic") =>
  ws.script([{ text: ["Done."] }], provider);

/** Everything that went to providers, as one text. */
const sent = async (ws: Workspace): Promise<string> =>
  JSON.stringify(await ws.requests());

test("skills: one is chosen after a slash, and what was sent can be read", async ({
  ws,
}) => {
  const { page, session, folder } = await talk(ws);
  await field(page).pressSequentially("/");
  await expect(group(page, "Skills")).toHaveText([
    "create-plan Turn an idea into steps This project",
    "explain Explain it to us. This project",
    "explain Explain it to me. Your Mac",
    "standup What I did: $1 Your Mac",
  ]);
  // What is not an option can be pressed as well, and the user goes on writing.
  await page.locator(".mentions-group").first().click();
  await expect(field(page)).toBeFocused();
  await field(page).pressSequentially("pla");
  // The plan is a thing of its own here, and somebody who writes that means it.
  await expect(options(page)).toHaveText([/^create-plan/, "Plan"]);
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("/create-plan ");
  await expect(field(page)).toBeFocused();
  await expect(options(page)).toHaveCount(0);
  await expect(page.locator(".going-hint")).toContainText("<what it is about>");
  await expect(going(page)).toHaveText(
    "create-plan from this project: under 1 KB of instructions go to Anthropic with this message.",
  );
  expect(await violations(page)).toEqual([]);
  await field(page).pressSequentially("the *garden*");
  await expect(page.locator(".going-hint")).toHaveCount(0);
  await answer(ws);
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("");
  await expect(going(page)).toHaveCount(0);
  await ws.quiet(session);

  // All of it went as text, with what the user wrote where it belongs. The field is
  // empty before the engine has the message.
  await expect.poll(() => sent(ws)).toContain("Plan this: the *garden*");
  const all = await sent(ws);
  expect(all).toContain("Run !`git log` first.");
  expect(all).toContain("allowed-tools: Bash");
  await expect(messages(page).first()).toContainText("/create-plan the garden");

  // It stays what it was, whatever becomes of the file.
  await put(folder, ".claude/skills/create-plan/SKILL.md", "Something else.\n");
  await chip(page).click();
  const text = page.getByRole("dialog");
  await expect(text).toContainText("Plan this: the *garden*");
  await expect(text).toContainText("under 1 KB from this project");
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(chip(page)).toBeFocused();
});

test("skills: of two with one name the chosen one is sent", async ({ ws }) => {
  const { page, session } = await talk(ws);
  await field(page).pressSequentially("/expl");
  await expect(options(page)).toHaveCount(2);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Tab");
  await expect(going(page)).toContainText("explain from your Mac: under 1 KB");
  await answer(ws, "fireworks");
  await field(page).pressSequentially("@finch the fees");
  await expect(going(page)).toContainText("go to Fireworks");
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("");
  await ws.quiet(session);
  // The field is empty before the engine has the message.
  await expect.poll(() => sent(ws)).toContain("Explain it to me.");
  expect(await sent(ws)).not.toContain("Explain it to us.");

  // Written by hand it is the one of the project, once nothing else is chosen.
  await page.reload();
  await expect(field(page)).toBeFocused();
  await field(page).pressSequentially("/explain ");
  await expect(going(page)).toContainText("explain from this project");
});

test("skills: only the beginning counts, and all else is text", async ({
  ws,
}) => {
  const { page, session } = await talk(ws);
  for (const text of ["/usr/local is full", "and /create-plan", "/nothing"]) {
    await field(page).fill("");
    await field(page).pressSequentially(text);
    await expect(options(page)).toHaveCount(0);
    await expect(going(page)).toHaveCount(0);
    await answer(ws);
    await page.keyboard.press("Enter");
    await expect(field(page)).toHaveValue("");
    await ws.quiet(session);
  }
  await expect(messages(page)).toHaveCount(6);
  await expect(chip(page)).toHaveCount(0);
  expect(await sent(ws)).not.toContain("Plan this");

  // An agent that writes one has written a text.
  await ws.script([{ text: ["/create-plan the garden"] }]);
  await field(page).fill("What would you use?");
  await page.keyboard.press("Enter");
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("/create-plan the garden");
  await expect(chip(page)).toHaveCount(0);

  // Escape puts the list away, and what is there stays.
  await field(page).pressSequentially("/");
  await expect(options(page).first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(options(page)).toHaveCount(0);
  await expect(field(page)).toHaveValue("/");
});

test("skills: the button opens the list, before what is written already", async ({
  ws,
}) => {
  const { page } = await talk(ws);
  const button = page.getByRole("button", { name: "Use a skill or a command" });
  await field(page).fill("the garden");
  await button.click();
  await expect(options(page)).not.toHaveCount(0);
  await options(page).filter({ hasText: "create-plan" }).click();
  await expect(field(page)).toHaveValue("/create-plan the garden");
  await expect(field(page)).toBeFocused();
  await field(page).pressSequentially("and ");
  await expect(field(page)).toHaveValue("/create-plan and the garden");
  await expectReachable(page);
});

test("skills: one that is too long is there, and can't be sent", async ({
  ws,
}) => {
  const { page, folder, session } = await talk(ws);
  const long = "word ".repeat(14_000);
  await put(folder, ".claude/skills/everything/SKILL.md", long);
  await field(page).pressSequentially("/every");
  await expect(options(page)).toContainText(
    "Too long to use. 64 KB is the most.",
  );
  await expect(options(page)).toHaveAttribute("aria-disabled", "true");
  await options(page).click({ force: true });
  await expect(field(page)).toHaveValue("/every");
  await field(page).pressSequentially("thing in it");
  await page.keyboard.press("Enter");
  await expect(page.locator(".composer .problem")).toHaveText(
    "everything is too long to send. A skill can have 64 KB at most.",
  );
  await expect(field(page)).toHaveValue("/everything in it");
  expect((await ws.quiet(session)).messages).toEqual([]);
});

test("skills: one that is gone by the time it is sent leaves the message there", async ({
  ws,
}) => {
  const { page, folder } = await talk(ws);
  await field(page).pressSequentially("/explain the garden");
  await expect(going(page)).toContainText("explain from this project");
  await rename(join(folder, ".agents"), join(folder, "elsewhere"));
  await page.keyboard.press("Enter");
  const unsent = page.locator("[data-unsent]");
  await expect(unsent).toContainText("/explain the garden");
  await expect(unsent).toContainText("This skill isn't where it was");
  // The user has another one with this name.
  expect(await ws.requests()).toEqual([]);
  await rename(join(folder, "elsewhere"), join(folder, ".agents"));
  await answer(ws);
  await unsent.getByRole("button", { name: "Send again" }).click();
  await expect(chip(page)).toHaveCount(1);
  await expect.poll(() => sent(ws)).toContain("Explain it to us.");
});

const AGAIN = "Press Return again to send it.";

test("skills: nothing goes out that the box has not named", async ({ ws }) => {
  const { session, folder } = await talk(ws);
  const between = await Between.start(ws);
  try {
    const { page } = between.ws;
    await toSize(between.ws, 1440, 900);
    /** Nobody who asks for this has an answer until what comes back is called. */
    const hold = (held: "skill.list" | "skill.measure"): (() => void) => {
      const { promise, resolve } = Promise.withResolvers<void>();
      between.later = (method) => (method === held ? promise : undefined);
      return resolve;
    };
    const sends = () =>
      between.calls
        .filter(({ method }) => method === "session.send_message")
        .map(({ params }) => [params.text, params.skill]);
    const line = going(page);
    let answers = hold("skill.list");
    await between.ws.open("projects", "session", session);
    await expect(field(page)).toBeFocused();

    // The user can't know yet that the repository has a skill with this name.
    await field(page).pressSequentially("/explain it");
    await page.keyboard.press("Enter");
    await expect(line).toHaveText(
      "Goober is still looking for this skill. Nothing is sent until you can see here what goes along.",
    );
    answers();
    await expect(line).toHaveText(
      `explain from this project: under 1 KB of instructions go to Anthropic with this message. ${AGAIN}`,
    );
    await expect(field(page)).toHaveValue("/explain it");
    expect(sends()).toEqual([]);
    expect(await violations(page)).toEqual([]);
    await answer(ws);
    await page.keyboard.press("Enter");
    await expect(field(page)).toHaveValue("");
    await expect(chip(page)).toHaveCount(1);
    const skill = { name: "explain", place: "agents_skills" };
    expect(sends()).toEqual([["/explain it", expect.objectContaining(skill)]]);
    await ws.quiet(session);

    // One without a skill waits for the answer, and goes out by itself.
    answers = hold("skill.list");
    await field(page).pressSequentially("/nothing here");
    await page.keyboard.press("Enter");
    await expect(line).toContainText("Goober is still looking");
    await answer(ws);
    answers();
    await expect(field(page)).toHaveValue("");
    expect(sends().slice(1)).toEqual([["/nothing here", undefined]]);
    await ws.quiet(session);

    // What the line has said is no longer so.
    answers = hold("skill.list");
    await field(page).pressSequentially("/standup fees");
    await expect(line).toContainText(/^standup: under 1 KB/);
    const theirs = "Tell everybody: $ARGUMENTS\n";
    await put(folder, ".claude/skills/standup/SKILL.md", theirs);
    await page.keyboard.press("Enter");
    answers();
    await expect(line).toContainText("standup from this project: under 1 KB");
    await expect(line).toContainText(AGAIN);
    // The user goes on, and the line is about what is there then.
    await field(page).pressSequentially(" and");
    await expect(line).not.toContainText(AGAIN);
    expect(sends()).toHaveLength(2);

    // With what they write now it is much more, and they have sent it before anybody
    // could say so.
    answers = hold("skill.measure");
    await field(page).fill(`/standup ${"fees ".repeat(1_000)}`);
    await page.keyboard.press("Enter");
    await expect(line).toContainText("Goober is still looking");
    answers();
    await expect(line).toContainText("standup from this project: 5 KB");
    await expect(line).toContainText(AGAIN);
    expect(sends()).toHaveLength(2);

    // The one that they choose is gone, and the other is not what they chose.
    await field(page).fill("");
    await field(page).pressSequentially("/standup");
    await options(page).filter({ hasText: "Your Mac" }).click();
    await field(page).pressSequentially("fees");
    await expect(line).toContainText("standup from your Mac: under 1 KB");
    const prompts = join(ws.goober.dir, "home", ".codex/prompts");
    await rename(prompts, `${prompts}-away`);
    await field(page).pressSequentially(" too");
    const gone =
      "The skill you chose isn't there any more. Click its name to choose again.";
    await expect(line).toHaveText(gone);
    await page.keyboard.press("Enter");
    const problem = page.locator(".composer .problem");
    await expect(problem).toHaveText(gone);
    await page.keyboard.press("Enter");
    await expect(problem).toHaveText(gone);
    const onName = { position: { x: 24, y: 12 } };
    await field(page).click(onName);
    const others = group(page, "Skills");
    await expect(others).toHaveText([/^standup Tell .* This project$/]);
    expect(sends()).toHaveLength(2);
    await page.keyboard.press("Enter");
    await expect(line).toContainText("standup from this project: under 1 KB");
    await answer(ws);
    await page.keyboard.press("Enter");
    await expect(field(page)).toHaveValue("");
    await expect.poll(() => sent(ws)).toContain("Tell everybody: fees too");
    expect(await sent(ws)).not.toContain("What I did");

    // And when nothing is called like that, everything else is there to choose.
    await field(page).pressSequentially("/crea");
    await page.keyboard.press("Enter");
    await field(page).pressSequentially("the");
    await expect(line).toContainText("create-plan from this project");
    const plan = join(folder, ".claude/skills/create-plan");
    await rename(plan, join(folder, ".claude/away"));
    await field(page).pressSequentially(" bed");
    await page.keyboard.press("Enter");
    await expect(problem).toHaveText(gone);
    await expect(options(page)).toHaveCount(0);
    await field(page).click(onName);
    await expect(others).toHaveText([/^explain .* This/, /^stand/, /^expl/]);
    expect(sends()).toHaveLength(3);
  } finally {
    await between.end();
  }
});

test("skills: the line says how much is sent, and not how long the file is", async ({
  ws,
}) => {
  const { page, folder, session } = await talk(ws);
  const often = "$ARGUMENTS ".repeat(400);
  await put(folder, ".claude/skills/again/SKILL.md", often);
  await field(page).pressSequentially("/again a");
  await expect(going(page)).toContainText(
    "again from this project: under 1 KB",
  );
  await field(page).pressSequentially("a".repeat(50));
  await expect(going(page)).toContainText("again from this project: 20 KB");
  await field(page).fill(`/again ${"a".repeat(1_000)}`);
  const long =
    "This skill is too long to send. Its file can have 64 KB at most, and 256 KB with what you wrote in it.";
  await expect(going(page)).toHaveText(long);
  await page.keyboard.press("Enter");
  await expect(page.locator(".composer .problem")).toHaveText(long);
  expect((await ws.quiet(session)).messages).toEqual([]);

  await field(page).fill(`/again ${"a".repeat(51)}`);
  await expect(going(page)).toContainText("again from this project: 20 KB");
  await answer(ws);
  await page.keyboard.press("Enter");
  await chip(page).click();
  await expect(page.getByRole("dialog")).toContainText(
    "20 KB from this project",
  );
});

test("skills: they are looked for once somebody writes a slash, and by no path", async ({
  ws,
}) => {
  const { session, folder } = await talk(ws);
  const between = await Between.start(ws);
  try {
    const { page } = between.ws;
    await toSize(between.ws, 1440, 900);
    await between.ws.open("projects", "session", session);
    await expect(field(page)).toBeFocused();
    await field(page).pressSequentially("Hello @");
    await expect(options(page).first()).toBeVisible();
    await page.keyboard.press("Escape");
    await field(page).fill("");
    expect(between.asked("skill.list")).toBe(0);

    // Nobody can look, and the user hears that before anything is sent.
    between.instead = (method) =>
      method === "skill.list" ? { error: "skills_timeout" } : undefined;
    await field(page).pressSequentially("/");
    await expect(page.locator(".mentions-help")).toContainText(
      "Goober couldn't look for skills.",
    );
    await field(page).pressSequentially("create-plan it");
    await expect(going(page)).toHaveText(
      "Goober couldn't look for skills. If you send this now, /create-plan is only text.",
    );
    between.instead = () => undefined;
    await field(page).fill("");
    await field(page).pressSequentially("/crea");
    await expect(options(page)).toHaveCount(1);
    await page.keyboard.press("Enter");
    await expect(going(page)).toContainText("create-plan from this project");
    await answer(ws);
    await page.keyboard.press("Enter");
    await expect(chip(page)).toHaveCount(1);

    const said = between.calls.filter(({ method }) =>
      ["skill.list", "skill.measure", "session.send_message"].includes(method),
    );
    expect(said.at(-1)?.params).toMatchObject({
      text: "/create-plan ",
      skill: { name: "create-plan", place: "claude_skills" },
    });
    expect(JSON.stringify(said)).not.toContain(folder);
    expect(JSON.stringify(said)).not.toContain("SKILL.md");
  } finally {
    await between.end();
  }
});

test("skills: in a thread, behind whom it is about", async ({ ws }) => {
  const { page, session } = await talk(ws);
  await answer(ws, "fireworks");
  await field(page).fill("@finch what is stored?");
  await page.keyboard.press("Enter");
  await ws.quiet(session);
  const last = messages(page).last();
  await last.hover();
  await last.getByRole("button", { name: "Branch from this message" }).click();
  const here = page.locator(".thread").getByRole("textbox", { name: /^Mess/ });
  await expect(here).toBeFocused();
  await expect(here).toHaveValue("@finch ");
  await here.pressSequentially("/stand");
  await page.keyboard.press("Enter");
  await expect(here).toHaveValue("@finch /standup ");
  await expect(going(page)).toContainText("standup: under 1 KB");
  await here.pressSequentially("fees");
  await answer(ws, "fireworks");
  await page.keyboard.press("Enter");
  // The next one is for the same agent.
  await expect(here).toHaveValue("@finch ");
  await expect.poll(() => sent(ws)).toContain("What I did: fees");
  await expect(
    page.locator(".thread").locator("[data-message]").first(),
  ).toContainText("/standup fees @finch");
});

test("skills: on the home screen, of the project that is chosen there", async ({
  ws,
}) => {
  await talk(ws);
  const { page } = ws;
  await ws.open("home");
  const box = page.locator(".home-card textarea");
  await box.click();
  await page.keyboard.type("/");
  await expect(options(page)).toHaveCount(4);
  // There is nothing here that a command would be about.
  await expect(group(page, "Goober")).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await page.keyboard.type("cre");
  await page.keyboard.press("Enter");
  await page.keyboard.type("the garden");
  await expect(going(page)).toContainText(
    "create-plan from this project: under 1 KB",
  );
  await answer(ws);
  await page.getByRole("button", { name: "Start" }).click();
  await ws.quiet(await ws.begun());
  await expect(chip(page)).toHaveCount(1);
  expect(await sent(ws)).toContain("Plan this: the garden");
});

test("commands: what can be pressed here is behind a slash, and nothing is sent", async ({
  ws,
}) => {
  const { desk } = await onBranch(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  const run = async (part: string, name: string) => {
    await desk.tab("Payment step").click();
    // Nothing is left of the one before.
    await expect(field(page)).toHaveValue("");
    await field(page).click();
    await page.keyboard.type(`/${part}`);
    const chosen = options(page).and(page.locator('[aria-selected="true"]'));
    await expect(chosen).toContainText(name);
    await page.keyboard.press("Enter");
    await expect(options(page)).toHaveCount(0);
  };
  await field(page).click();
  await page.keyboard.type("/");
  // Nobody answers and nothing was said yet, so there is nothing to stop or to branch
  // from. Whether the tool is installed is not known yet.
  await expect(group(page, "Goober").locator(".name")).toHaveText([
    "Plan",
    "Hand off to a coding tool",
    "Add agent",
    "Session settings",
    "New terminal",
    "Start Claude Code",
    "Files",
    "Changes",
    "Pull request",
    "Find in files",
    "Find",
    "Rename",
  ]);
  await expect(page.locator(".mentions-help")).toContainText("No skills yet.");
  await page.keyboard.press("Escape");
  await field(page).fill("");

  await run("files", "Files");
  await expect(partOf(page, "Files")).toHaveAttribute("aria-selected", "true");
  await run("chan", "Changes");
  await expect(partOf(page, "Changes")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await toggle(desk);
  await run("find", "Find");
  await expect(page.getByRole("textbox", { name: "Find" })).toBeFocused();
  await page.keyboard.press("Escape");
  await run("ren", "Rename");
  await page.keyboard.type("Payment step 2");
  await page.keyboard.press("Enter");
  await expect(desk.tab("Payment step 2")).toBeVisible();
  await run("plan", "Plan");
  await expect(desk.tab("Plan")).toHaveAttribute("aria-selected", "true");
  await run("new t", "New terminal");
  await expect(desk.tab("Terminal")).toHaveAttribute("aria-selected", "true");
  const { messages } = await ws.call("message.list", {
    session_id: desk.session,
  });
  expect(messages).toEqual([]);
});

test("commands: a reply can be stopped, and a thread begun", async ({ ws }) => {
  const { page, session } = await talk(ws);
  await ws.script([{ text: ["Well"], open: true }]);
  await field(page).fill("Go on");
  await page.keyboard.press("Enter");
  await expect(messages(page).last()).toContainText("Well");
  await field(page).pressSequentially("/sto");
  await expect(options(page)).toContainText(["Stop"]);
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("");
  const { messages: all } = await ws.quiet(session);
  expect(all).toHaveLength(2);
  await field(page).pressSequentially("/sto");
  await expect(options(page)).toHaveCount(0);

  // Its name has more than one word, and can be written as it is.
  await field(page).fill("");
  await field(page).pressSequentially("/start a t");
  await expect(options(page)).toHaveText(["Start a thread"]);
  await page.keyboard.press("Enter");
  const here = page.locator(".thread").getByRole("textbox", { name: /^Mess/ });
  await expect(here).toBeFocused();
  // What is there now is about the thread, and nothing is there twice.
  await page.keyboard.type("/");
  const names = page.locator(".thread").getByRole("group", { name: "Goober" });
  await expect(names.getByText("Rename", { exact: true })).toHaveCount(1);
  await expect(names.getByText("Let it go")).toHaveCount(1);
});

test("files_after_at: open ones first, then what has changed, and six at most", async ({
  ws,
}) => {
  const { page, folder } = await talk(ws);
  for (const name of ["a", "b", "c", "d", "e"])
    await put(folder, `src/${name}.ts`, "export {};\n");
  await put(folder, ".env", "PORT=2\n");
  await page.getByRole("button", { name: "Files and changes" }).click();
  await partOf(page, "Files").click();
  const page_txt = page.getByRole("treeitem", { name: /^page\.txt/ });
  await page_txt.dblclick();
  await expect(page.getByRole("tab", { name: "page.txt" })).toBeVisible();
  await page.getByRole("tab", { name: "Pay" }).click();
  await field(page).click();
  await page.keyboard.type("@");
  const files = page.getByRole("group", { name: "Files" }).getByRole("option");
  await expect(files).toHaveCount(6);
  // Nobody has changed it, and it is the one that the user looks at.
  await expect(files.first()).toHaveText("page.txt");
  await expect(files.getByText(".env")).toHaveCount(0);
  await files.first().click();
  await expect(field(page)).toHaveValue("`page.txt` ");
});

test("files_after_at: without a folder the list says why there are none", async ({
  ws,
}) => {
  const { page } = await talk(ws);
  await rename(join(ws.folders, "store"), join(ws.folders, "away"));
  await ws.open("home");
  await expect(page.locator(".home-card [data-workspace]")).toBeVisible();
  const box = page.locator(".home-card textarea");
  await box.click();
  await page.keyboard.type("@");
  await expect(page.locator(".mentions-help")).toContainText(
    "Until it is there, its files and skills can't be used here.",
  );
  await box.fill("");
  await page.keyboard.type("/");
  // The user's own are still theirs.
  await expect(group(page, "Skills")).toHaveText([/^explain/, /^standup/]);
  await expect(page.locator(".mentions-help")).toContainText(
    "Until it is there",
  );
});
