// Agents that read the files of a project: the question before they do, what the
// conversation shows of it, and what is different after it.

import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { AgentReading, DecisionList, Versioned } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { addTask, listed, Plan } from "./plan.ts";
import { goesOnIn, goHome, itemOn, linesOn, toastOn } from "./waiting.ts";
import {
  checkout,
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const field = (page: Page) => page.getByRole("textbox", { name: /^Message/ });
const messages = (page: Page) => page.locator(".message");
const lines = (page: Page) => page.locator(".read-line");
const bar = (page: Page, kind: string) => page.locator(`[data-bar="${kind}"]`);

const read = (path: string) => ({ tool: "read_file", arguments: { path } });
const folder = (path: string) => ({ tool: "list_files", arguments: { path } });
/** As a name is in a sentence, so what it holds can't turn the rest around. */
const named = (name: string) => `\u2068${name}\u2069`;
const NEEDS = { input: 1500, output: 60 };
const LINK = "https://docs.example.com/retries?x=1";

const WHAT_A_YES_MEANS =
  "They can't change anything. What they read is sent to Anthropic and Fireworks. Goober leaves out files that git ignores and hides most secrets, but it can't find every one.";

/** Margo and Finch in a project that has a few files, and its session is open. */
async function shop(
  ws: Workspace,
  reads: AgentReading = "on",
): Promise<Awaited<ReturnType<Workspace["talk"]>>> {
  const at = join(ws.folders, "shop");
  await mkdir(join(at, "src"), { recursive: true });
  const long = Array.from({ length: 900 }, (_, at) => `line ${at + 1}`);
  await writeFile(join(at, "README.md"), "# Shop\n\nIt sells peas.\n");
  await writeFile(join(at, "src/deliver.ts"), "export const waits = [60];\n");
  await writeFile(join(at, "src/long.ts"), long.join("\n"));
  // It turns around what comes after it, wherever that is drawn.
  await writeFile(join(at, "src/\u202egnp.ts"), "export const no = 1;\n");
  const talk = await ws.talk("Retries", reads);
  await show(ws, talk.session);
  return talk;
}

async function show(ws: Workspace, session: string): Promise<void> {
  await ws.open("projects", "session", session);
  await expect(field(ws.page)).toBeFocused();
}

async function send(ws: Workspace, text: string): Promise<void> {
  await field(ws.page).fill(text);
  await ws.page.keyboard.press("Enter");
}

/** Say it, and wait until everybody has answered with what is scripted. */
async function say(
  ws: Workspace,
  session: string,
  text: string,
  ...replies: object[]
): Promise<Locator> {
  await ws.script(replies);
  await send(ws, text);
  await expect(
    messages(ws.page).filter({ hasText: text }).last(),
  ).toBeVisible();
  // The engine has it by then, so whoever answers has begun.
  await expect(ws.page.locator("[data-unsent]")).toHaveCount(0);
  await ws.quiet(session);
  await expect(bar(ws.page, "writing")).toHaveCount(0);
  return messages(ws.page).last();
}

/** How many tools each request to a provider had with it, the oldest first. */
async function tools(ws: Workspace): Promise<number[]> {
  const sent = (await ws.requests()) as { tools: unknown[] }[];
  return sent.map(({ tools }) => tools.length);
}

test("existing_project_notice_once: nothing is read before there is an answer, and it is asked once", async ({
  ws,
}) => {
  const { session, project } = await shop(ws, "not_told");
  const { page } = ws;
  const question = bar(page, "reading");
  await expect(question).toContainText("Let agents read this project's files?");
  await expect(question).toContainText(WHAT_A_YES_MEANS);
  expect(await violations(page)).toEqual([]);

  // Somebody can go on without an answer, and then nobody reads anything.
  await say(ws, session, "Where do we wait?", { text: ["I can't look."] });
  expect(await tools(ws)).toEqual([0]);
  await expect(question).toHaveCount(1);
  // It is asked on the page for a new session as well, which is where most begin.
  await ws.open("projects", "project", project, "new");
  await expect(question).toHaveCount(1);
  await question.getByRole("button", { name: "Let them read" }).click();
  await expect(question).toHaveCount(0);
  await expect(toastOn(page)).toContainText(
    `Agents can read the files of ${named("checkout")} now.`,
  );
  await expect(page.locator("textarea")).toBeFocused();

  await show(ws, session);
  await expect(question).toHaveCount(0);
  const reply = await say(
    ws,
    session,
    "And now?",
    { asks: [read("src/deliver.ts")], usage: NEEDS },
    { text: ["60 seconds."] },
  );
  await expect(lines(page)).toHaveText("Read 1 file");
  await expect(reply).toContainText("60 seconds.");
  expect((await tools(ws)).slice(1).every((count) => count > 0)).toBe(true);
});

test("a no is an answer: the keyboard is in the field, and the settings have the switch", async ({
  ws,
}) => {
  const { session, project } = await shop(ws, "not_told");
  const { page } = ws;
  // The question is before the field, so it is one step back from there.
  await page.keyboard.press("Shift+Tab");
  const no = bar(page, "reading").getByRole("button", { name: "Don't" });
  await expect(no).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(bar(page, "reading")).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  await say(ws, session, "Where do we wait?", { text: ["I can't look."] });
  expect(await tools(ws)).toEqual([0]);

  await toastOn(page).getByRole("link", { name: "Project settings" }).click();
  const reads = page.getByRole("checkbox", {
    name: "Let agents read this project's files",
  });
  await expect(reads).not.toBeChecked();
  await expect(page.locator("main")).toContainText(WHAT_A_YES_MEANS);
  await reads.check();
  await expect
    .poll(() => ws.call("project.agent_reading", { id: project }))
    .toMatchObject({ agent_reading: "on" });
  expect(await violations(page)).toEqual([]);
});

test("read_line_and_paths: what was read stands above the reply, and opens", async ({
  ws,
}) => {
  const { session } = await shop(ws);
  const { page } = ws;
  await say(
    ws,
    session,
    "How long do we wait?",
    {
      asks: [read("README.md"), read("src/deliver.ts"), folder("")],
      usage: NEEDS,
    },
    { asks: [read("src/\u202egnp.ts"), read("src/long.ts")], usage: NEEDS },
    { text: ["60 seconds."] },
  );
  const line = lines(page);
  const button = line.getByRole("button", { name: /^Read / });
  await expect(button).toHaveText("Read 4 files and 1 folder");
  await expect(button).toHaveAttribute("aria-expanded", "false");
  await expect(line.locator("li")).toHaveCount(0);

  await button.focus();
  await page.keyboard.press("Enter");
  await expect(button).toHaveAttribute("aria-expanded", "true");
  const names = line.locator("li");
  await expect(names).toHaveCount(5);
  await expect(names.nth(1)).toContainText("src/deliver.ts");
  await expect(line).toContainText("The project's top folder");
  // Which part of a long one it was, and a name can't turn the line around.
  await expect(names.filter({ hasText: "src/long.ts" })).toContainText(
    /lines 1 to \d+/,
  );
  await expect(line).toContainText("U+202E");
  expect(await line.innerText()).not.toContain("\u202e");
  await expect(line).not.toContainText("sells peas");
  expect(await violations(page)).toEqual([]);

  // No agent hears of the line. What it has read is not said again either.
  await say(ws, session, "Thanks.", { text: ["Sure."] });
  const last = JSON.stringify((await ws.requests()).at(-1));
  expect(last).toContain("60 seconds.");
  for (const never of ["Read 4 files", "src/long.ts", "sells peas"])
    expect(last).not.toContain(never);

  // The names go with the message.
  const { messages: all } = await ws.quiet(session);
  const { id } = all[1] as { id: string };
  await ws.call("message.purge", { id });
  await expect(lines(page)).toHaveCount(0);
  const kept = await ws.goober.call("message.files_read", { id });
  expect(JSON.stringify(kept)).not.toContain("deliver.ts");
});

test("reading_shows_while_it_goes_on: one can see it, and stop it", async ({
  ws,
}) => {
  const { session, project } = await shop(ws);
  const { page } = ws;
  const reading = [
    { asks: [read("README.md")], usage: NEEDS },
    { asks: [read("src/deliver.ts")], usage: NEEDS, open: true },
  ];
  await ws.script(reading);
  await send(ws, "How long do we wait?");
  await expect(lines(page)).toHaveText("Read 1 file");
  await expect(messages(page).last()).toContainText("is reading files");
  await expect(bar(page, "writing")).toContainText(
    `${named("Margo")} is reading files.`,
  );
  await expect(messages(page).last().locator(".skeleton")).toBeVisible();
  await bar(page, "writing").getByRole("button", { name: "Stop" }).click();
  await ws.quiet(session);
  await expect(bar(page, "writing")).toHaveCount(0);

  // Turning it off in the middle ends the reply, and says why.
  await ws.script(reading);
  await send(ws, "Once more?");
  await expect(lines(page)).toHaveCount(2);
  await ws.call("project.set_agent_reading", { id: project, on: false });
  await ws.more({});
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText(
    `You turned off reading files while ${named("Margo")} was at it`,
  );
});

test("cant_read_badge: a model that refuses is said to, and can be tried again", async ({
  ws,
}) => {
  const { session, margo, project } = await shop(ws);
  const { page } = ws;
  await say(
    ws,
    session,
    "How long do we wait?",
    { error: { code: "rejected", status: 400 } },
    { text: ["I only know what you tell me."] },
  );
  const why =
    "can't read files. Its model refused when it was offered to look something up, so it only knows what is said to it.";
  await expect(bar(page, "cant-read")).toContainText(why);
  await bar(page, "cant-read").getByRole("button", { name: "Got it" }).click();
  await expect(bar(page, "cant-read")).toHaveCount(0);

  await ws.open("projects", "project", project, "settings");
  await expect(page.locator(".reading-cant")).toContainText(why);
  await expect(page.locator("main")).toContainText("is sent to Fireworks.");
  await ws.open("agents", margo);
  const card = page.locator("[data-cant-read]");
  await expect(card).toContainText(why);
  expect(await violations(page)).toEqual([]);
  await card.getByRole("button", { name: "Try again" }).click();
  await expect(card).toHaveCount(0);
  await expect(toastOn(page)).toContainText("offered files again");
});

test("mark_after_reading: a task and a decision say so, and no number key decides", async ({
  ws,
}) => {
  const { session, project } = await shop(ws);
  const { page } = ws;
  const MARK = "ritten after reading files";
  await say(ws, session, "What is to be done?", {
    text: [`This.\n\n${listed({ title: "Sow beans" })}`],
  });
  await expect(messages(page).last()).toContainText("suggests 1 task");
  await expect(page.locator("main")).not.toContainText(MARK);
  const asks = (question: string) => ({
    text: [
      `Two fit.\n\nDECISION: ${question}\n- Left\n- Right\ntake: 1 | because: Sun.\n`,
    ],
  });
  await say(ws, session, "Ask me.", asks("Which row?"));
  await say(
    ws,
    session,
    "Look first.",
    { asks: [read("README.md")] },
    { text: [`That.\n\n${listed({ title: "Sow peas" })}`] },
  );
  await messages(page).last().locator(".under-open").click();
  await expect(messages(page).last()).toContainText(MARK);
  await say(
    ws,
    session,
    "Look, and ask me.",
    { asks: [read("README.md")] },
    asks("Which bed?"),
  );

  // The plan has both, and says it of one of them.
  await ws.open("projects", "session", session, "plan");
  const { at } = new Plan(page);
  await expect(at).toContainText("Sow beans");
  await expect(at.getByText(MARK)).toHaveCount(1);
  expect(await violations(page)).toEqual([]);

  // As the page asks for them, so whatever a key has done came before.
  const open = () =>
    page.evaluate(async (project_id) => {
      const params = { project_id, scope: "all" } as const;
      const answer = await window.goober.invoke("decisions.list", params);
      const { result } = answer as { result: Versioned<DecisionList> };
      return result.value.open.length;
    }, project);
  const choose = (at: number) =>
    itemOn(page).getByRole("button", { name: `Choose answer ${at}` });
  const show = async (question: string) => {
    const line = linesOn(page).filter({ hasText: question });
    const item = itemOn(page).filter({ hasText: question });
    await expect(line.or(item)).toBeVisible();
    if (await line.isVisible()) await line.click();
    await expect(item).toBeFocused();
    await expect(choose(1)).toHaveAttribute("data-ready", "true");
  };
  await goHome(ws);
  await show("Which row?");
  expect(await open()).toBe(2);
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await expect(itemOn(page)).toContainText("Press 1 or 2 to choose.");
  await page.keyboard.press("1");
  await expect.poll(open).toBe(1);
  await show("Which bed?");
  await expect(itemOn(page)).toContainText("The number keys are off here");
  await page.keyboard.press("1");
  expect(await open()).toBe(1);
  // It isn't only that it was too early for one.
  await expect(itemOn(page)).not.toContainText("too soon");
  await expect(choose(1)).toBeEnabled();
  await choose(1).click();
  await expect.poll(open).toBe(0);
});

test("links_ask_after_reading: also to a site that is allowed", async ({
  ws,
}) => {
  const { session } = await shop(ws);
  const { page } = ws;
  await ws.goober.app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  const opened = () =>
    ws.goober.app.evaluate(
      () => (globalThis as unknown as { opened: string[] }).opened,
    );
  await ws.call("links.allow_site", { host: "docs.example.com" });
  await say(ws, session, "Where is that?", { text: [`See ${LINK}`] });
  const link = messages(page).last().locator("a");
  await link.click();
  await expect.poll(opened).toEqual([LINK]);

  await say(
    ws,
    session,
    "And in the files?",
    { asks: [read("README.md")] },
    { text: [`See ${LINK}`] },
  );
  await link.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel("Address")).toHaveValue(LINK);
  await expect(dialog).toContainText("This was written after files were read");
  await expect(dialog.getByRole("checkbox")).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  expect(await opened()).toHaveLength(1);
  await dialog.getByRole("link", { name: "Open" }).click();
  await expect.poll(opened).toEqual([LINK, LINK]);
});

test("one_question_three_answers: in the middle of a reply there are three ways on", async ({
  ws,
}) => {
  const { session } = await shop(ws);
  const { page } = ws;
  await ws.call("limits.set", { burst_ask: { micro_usd: 300_000 } });
  const costly = [
    {
      asks: [read("README.md"), read("src/deliver.ts")],
      usage: { input: 40_000, output: 900 },
    },
    { text: ["60 seconds."], usage: { input: 3000, output: 20 } },
  ];
  const question = bar(page, "question");
  await ws.script(costly);
  await send(ws, "Read all of it.");
  await expect(question).toContainText(
    /Let \u2068Margo\u2069 go on for up to \$\d+\.\d\d more\?/,
  );
  await expect(question).toContainText(/It has read 2 files for \$\d+\.\d\d/);
  await expect(messages(page).last()).toContainText("waits for your answer");
  await expect(question.getByRole("button")).toHaveText([
    "Go on",
    /^Answer with what it has, up to \$\d+\.\d\d$/,
    "Stop",
  ]);
  expect(await violations(page)).toEqual([]);
  // It says what it is at most, and that is what it is.
  const upTo = Number(
    /up to \$([\d.]+)/.exec(
      await question.getByRole("button", { name: /^Answer/ }).innerText(),
    )?.[1],
  );
  const spent = async () =>
    (await ws.call("usage.today", {})).spent_micro_usd / 1_000_000;
  const before = await spent();
  await question.getByRole("button", { name: /^Answer/ }).click();
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("60 seconds.");
  expect((await spent()) - before).toBeLessThanOrEqual(upTo);
  const last = (await ws.requests()).at(-1) as { last: boolean };
  expect(last.last).toBe(true);

  await ws.script(costly);
  await send(ws, "Again.");
  await question.getByRole("button", { name: "Go on" }).click();
  await ws.quiet(session);
  await expect(messages(page).last()).toContainText("60 seconds.");
  await expect(question).toHaveCount(0);

  await ws.script(costly);
  await send(ws, "And again.");
  await question.getByRole("button", { name: "Stop" }).click();
  await ws.quiet(session);
  await expect(messages(page).last()).not.toContainText("60 seconds.");
});

test("switch_and_sentence: a new project says it before it is there", async ({
  ws,
}) => {
  await shop(ws);
  const { page } = ws;
  const make = async (name: string, reads: boolean) => {
    await ws.folderDialog(await ws.folder(name));
    await ws.open("projects", "new-project");
    await page.getByRole("radio", { name: "A folder" }).check();
    const choice = page.getByRole("checkbox", {
      name: "Let agents read this project's files",
    });
    await expect(choice).toBeChecked();
    await expect(page.locator("main")).toContainText(WHAT_A_YES_MEANS);
    if (!reads) await choice.uncheck();
    await page.getByRole("button", { name: "Choose folder" }).click();
    await expect(page.getByLabel("Project name")).toHaveValue(name);
    await page.getByRole("button", { name: "Create project" }).click();
    await expect(page.locator("main h1")).toHaveText("New session");
    // The user has said it already, so nobody asks again.
    await expect(bar(page, "reading")).toHaveCount(0);
    const { items } = await ws.call("project.list", {});
    return items.find((each) => JSON.stringify(each.name).includes(name));
  };
  expect(await make("beans", true)).toMatchObject({ agent_reading: "on" });
  expect(await make("peas", false)).toMatchObject({ agent_reading: "off" });
});

test("reading_a11y_narrow: the question and the line fit a small window", async ({
  ws,
}) => {
  const { session } = await shop(ws, "not_told");
  const { page } = ws;
  await toSize(ws, 480, 700);
  const fits = () =>
    page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  const question = bar(page, "reading");
  await expect(
    question.getByRole("button", { name: "Don't" }),
  ).toBeInViewport();
  expect(await fits()).toBe(true);
  await question.getByRole("button", { name: "Let them read" }).click();
  await say(
    ws,
    session,
    "Look.",
    { asks: [read("src/long.ts")] },
    { text: ["Done."] },
  );
  await lines(page).getByRole("button").click();
  await expect(lines(page).locator("li")).toBeVisible();
  expect(await fits()).toBe(true);
  expect(await violations(page)).toEqual([]);
});

test("a file is named without its folders, and only one of the project is like that", async ({
  ws,
}) => {
  // Only a repository has a list of all its files.
  const at = await checkout(ws, "shop");
  await mkdir(join(at, "lib"));
  await writeFile(join(at, "lib/deliver.md"), "# Deliver\n");
  const { session } = await shop(ws);
  const { page } = ws;
  await writeFile(join(at, "src/deliver.md"), "# Deliver\n");
  const reply = await say(ws, session, "Where are the waits?", {
    text: [
      "In `long.ts:700`. Read `lib/deliver.md` too. Nobody knows which `deliver.md` is meant, and `ong.ts` is none.",
    ],
    usage: NEEDS,
  });
  const files = reply.locator(".text").getByRole("button");
  await expect(files).toHaveText(["long.ts:700", "lib/deliver.md"]);
  await expect(files.first()).toHaveAttribute("title", "Open src/long.ts");
  await files.first().click();
  await expect(page.locator("[data-wanted]")).toContainText("line 700");
});

test("beside a file the line above a message stays one line", async ({
  ws,
}) => {
  const { session } = await shop(ws);
  const { page } = ws;
  const reply = await say(ws, session, "Where are the waits?", {
    text: ["In `src/long.ts`."],
    usage: NEEDS,
  });
  await toSize(ws, 1024, 700);
  await reply.getByRole("button", { name: "src/long.ts" }).click();
  await expect(page.getByRole("tab", { name: "long.ts" })).toBeVisible();
  const header = reply.locator("header");
  const height = (what: string) =>
    header.locator(what).evaluate((it) => it.getClientRects()[0]?.height ?? 0);
  const word = await height(".message-time");
  expect(await height(".message-kind")).toBeLessThan(word * 1.6);
  expect(await height("h2")).toBeLessThan(word * 1.6);

  // The buttons lie over the end of it. They are there for the mouse and for keys.
  const bin = reply.getByRole("button", { name: "Delete this message" });
  await page.mouse.move(1, 1);
  await expect(bin).toBeHidden();
  await header.hover();
  await expect(bin).toBeVisible();
  const within = await header.boundingBox();
  const last = await bin.boundingBox();
  if (!within || !last) throw new Error("nothing is drawn");
  expect(last.x + last.width).toBeLessThanOrEqual(within.x + within.width + 1);
});

test("a file that an agent names opens beside the conversation, at its line", async ({
  ws,
}) => {
  const { session } = await shop(ws);
  const { page } = ws;
  const reply = await say(
    ws,
    session,
    "Where are the waits?",
    { asks: [read("src/deliver.ts"), folder("src")], usage: NEEDS },
    {
      text: [
        "In `src/deliver.ts`, and `src/long.ts:700` calls them. `src/new.ts` is missing. Not `../../secret.ts`, `/etc/hosts`, `src` or `waits.length`.",
      ],
      usage: NEEDS,
    },
  );
  const files = reply.locator(".text").getByRole("button");
  // Only what is there, and in the project.
  await expect(files).toHaveText(["src/deliver.ts", "src/long.ts:700"]);
  expect(await violations(page)).toEqual([]);

  await files.last().click();
  const tab = (name: string) => page.getByRole("tab", { name });
  await expect(tab("long.ts")).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("[data-wanted]")).toContainText("line 700");
  await expect(page.locator("[data-wanted]")).toBeInViewport();
  // What was said about it is still there to be read.
  await expect(files.first()).toBeInViewport();

  // The next one takes its place, also by a key.
  await files.first().focus();
  await page.keyboard.press("Enter");
  await expect(tab("deliver.ts")).toHaveAttribute("aria-selected", "true");
  await expect(tab("long.ts")).toHaveCount(0);

  // Of what it has read, a file opens and a folder is only named.
  await reply.getByRole("button", { name: /^Read 1 file/ }).click();
  const read1 = reply.locator(".read-line li");
  await expect(read1.getByRole("button")).toHaveText(["src/deliver.ts"]);

  // Somebody writes the missing one, and it can be opened the next time it is seen.
  await writeFile(join(ws.folders, "shop/src/new.ts"), "export {};\n");
  await expect(async () => {
    await ws.open("home");
    await show(ws, session);
    const all = ["src/deliver.ts", "src/long.ts:700", "src/new.ts"];
    await expect(files).toHaveText(all, { timeout: 1_000 });
  }).toPass();
});

test("a file that a task names opens beside the plan, and the title only opens the task", async ({
  ws,
}) => {
  const { session, project } = await shop(ws);
  const { page } = ws;
  await addTask(ws, project, session, {
    title: "Wait longer in `src/deliver.ts`",
    details: "The time is in `src/long.ts:700`. `src/new.ts` is missing.",
    done_when: "`src/deliver.ts` waits a minute",
  });
  await ws.open("projects", "session", session, "plan");
  const task = new Plan(page).task("Wait longer");
  await expect(task.locator(".named-file")).toHaveCount(0);
  await task.locator(".task-open").click();
  const files = task.locator(".task-body .named-file > button");
  await expect(files).toHaveText(["src/long.ts:700", "src/deliver.ts"]);
  expect(await violations(page)).toEqual([]);

  await files.first().click();
  const tab = (name: string) => page.getByRole("tab", { name });
  await expect(tab("long.ts")).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("[data-wanted]")).toContainText("line 700");
  // The plan stays where it is, with the task open.
  await expect(tab("Plan")).toHaveAttribute("aria-selected", "true");
  await expect(files.last()).toBeInViewport();
});
