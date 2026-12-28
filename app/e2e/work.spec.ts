// The work in every project, one line each: on Home, on the page of all projects,
// and at the top of the page of each. What runs in them and what waits is brought
// about as in use. What GitHub says is made up, and nobody asks it.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { PrRead, WorkOverview } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { drawerOf, onBranch, partOf } from "./drawer.ts";
import {
  failedOnes,
  MINUTE,
  type PullRequests,
  prTab,
  test as pullTest,
} from "./pull-requests.ts";
import { installTool, startRun } from "./tools.ts";
import {
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const linesOn = (page: Page): Locator => page.locator("main .work-line");
const lineOf = (page: Page, name: string): Locator =>
  linesOn(page).filter({ hasText: name });
const namesOn = (page: Page): Promise<string[]> =>
  linesOn(page).locator(".work-what > .name").allTextContents();
const stateOf = (line: Locator): Locator => line.locator("button.work-state");
const changesOf = (line: Locator): Locator => line.locator(".work-changes");
/** The part of a line that only the pointer can go to. */
const clickOn = (fact: Locator): Promise<void> =>
  fact.locator("xpath=../button").click();
const hash = (page: Page) => page.evaluate(() => location.hash);

/** Two projects: one with a branch and changes, and one in a plain folder. */
async function twoOfThem(ws: Workspace) {
  const { desk, made } = await onBranch(ws);
  await installTool(ws);
  await writeFile(join(made, "page.txt"), "one\ntwo\nthree\n");
  await git(made, "commit", "-qam", "Second");
  await writeFile(join(made, "new.txt"), "a\n");
  const { project: plain } = await ws.project([], {
    channel: "Platform",
    project: "Upgrade Node",
    folder: "tools",
  });
  return { desk, made, plain, cards: desk.project };
}

test("home_work_list: each project has a line, what needs the user is first, and each fact leads to it", async ({
  ws,
}) => {
  const { desk, plain, cards } = await twoOfThem(ws);
  const { page } = ws;
  const run = await startRun(ws, plain);
  await run.works();
  await ws.open("home");
  const [first, second] = [
    lineOf(page, "Upgrade Node"),
    lineOf(page, "Gift cards"),
  ];
  // What is at work comes before what is quiet.
  await expect
    .poll(() => namesOn(page))
    .toEqual(["Upgrade Node", "Gift cards"]);
  await expect(stateOf(first)).toContainText("Claude Code: at work");
  await expect(changesOf(first)).toHaveText("Not in git");
  await expect(stateOf(second)).toHaveCount(0);
  await expect(second).toContainText("branch goober/gift-cards");
  await expect(changesOf(second)).toHaveText("2 files+3");
  await expect(changesOf(second)).toHaveAttribute(
    "title",
    "2 files changed since the work began. 3 lines added, 0 removed. 1 file not committed.",
  );
  // The picture is for a day on which nothing runs.
  await expect(page.locator(".home-picture")).toHaveCount(0);
  await expect(page.locator(".home-work [data-waiting]")).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  // It is amber as soon as it asks. No line moves away for that.
  const other = await startRun(ws, cards);
  await other.works();
  await other.asks("pnpm test");
  await expect(stateOf(second)).toContainText(
    "Claude Code: asking you something",
  );
  await expect(page.locator(".home-work [data-waiting]")).toHaveCount(1);
  expect(await namesOn(page)).toEqual(["Upgrade Node", "Gift cards"]);
  await ws.open("projects");
  await ws.open("home");
  await expect
    .poll(() => namesOn(page))
    .toEqual(["Gift cards", "Upgrade Node"]);
  expect(await violations(page)).toEqual([]);

  // Its words lead to its terminal, and the rest of the line to the project.
  await stateOf(second).click();
  await expect(desk.tab("Claude Code")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await ws.open("home");
  await second.getByRole("link").click();
  await expect.poll(() => hash(page)).toContain(`#/projects/session/`);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(
    "Payment step",
  );
  await expect(drawerOf(page)).toHaveCount(0);
  await ws.open("home");
  await clickOn(changesOf(second));
  await expect(partOf(page, "Changes")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(drawerOf(page)).toContainText("new.txt");
});

test("projects_work_list: the same lines by channel, and below them what was put away", async ({
  ws,
}) => {
  const { plain } = await twoOfThem(ws);
  const { page } = ws;
  await ws.open("projects");
  // In the order of the sidebar.
  await expect
    .poll(() => namesOn(page))
    .toEqual(["Gift cards", "Upgrade Node"]);
  await expect(page.locator(".channel-row")).toHaveText(["Growth", "Platform"]);
  await expect(changesOf(lineOf(page, "Gift cards"))).toHaveText("2 files+3");
  await expect(page.locator("main")).toContainText(
    "Pull requests are off for 2 of these.",
  );
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  // Too narrow for columns: everything is there, and nothing is cut off.
  await toSize(ws, 860, 600);
  await expect(changesOf(lineOf(page, "Gift cards"))).toBeInViewport();
  const isWide = await page
    .locator(".screen")
    .evaluate((it) => it.scrollWidth > it.clientWidth);
  expect(isWide).toBe(false);

  await ws.call("project.close", { id: plain });
  await expect.poll(() => namesOn(page)).toEqual(["Gift cards"]);
  const away = page.getByRole("region", { name: "Closed" });
  await expect(away.getByRole("link")).toHaveText(/^Upgrade NodeClosed, /);
  await expect(page.locator("main")).toContainText("No open project");
});

test("project_page_order: how the work is doing, what runs, the sessions, and the folder last", async ({
  ws,
}) => {
  const { desk, cards } = await twoOfThem(ws);
  const { page } = ws;
  const run = await startRun(ws, cards);
  await run.works();
  await desk.spawn("/bin/cat");
  await ws.open("projects", "project", cards, "page");
  const facts = page.locator(".project-facts > li");
  await expect(facts).toHaveText([
    /^Branchgoober\/gift-cards/,
    /^Going onClaude Code: at work/,
    /^Changes2 files\+31 file not committed\.$/,
    /^Pull requestOff/,
  ]);
  await expect(page.locator("main h2")).toHaveText([
    "Running now",
    "Sessions",
    "Folder and branch",
  ]);
  const above = await page
    .getByRole("button", { name: "Move workspace to the Trash" })
    .evaluate((last) =>
      [...document.querySelectorAll("main a, main button")]
        .filter((it) => it !== last)
        .every(
          (it) =>
            (it.compareDocumentPosition(last) &
              Node.DOCUMENT_POSITION_FOLLOWING) >
            0,
        ),
    );
  expect(above).toBe(true);
  await expect(
    page.getByRole("region", { name: "Running now" }).getByRole("button"),
  ).toHaveText([/^Claude CodeAt work/, /^Terminal/]);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  await page.getByRole("button", { name: /^Changes/ }).click();
  await expect(partOf(page, "Changes")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(page.locator(".drawer :focus")).toHaveCount(1);
});

// With what GitHub says ------------------------------------------------------------

/** The overview says this about the pull request of every project. */
function remembers(it: PullRequests, pull_request: PrRead | null): void {
  const { between } = it;
  between.changed = (method, result) => {
    if (method !== "work.overview") return result;
    const { items } = result as WorkOverview;
    return {
      items: items.map((item) => ({
        ...item,
        pr_status_on: true,
        pull_request,
      })),
    };
  };
}

pullTest(
  "work_list_pull_request: its number and what is wrong with it, and a click opens it",
  async ({ pulls: begin }) => {
    const pulls = await begin();
    const { page, between } = pulls;
    remembers(pulls, null);
    pulls.status = failedOnes;
    await between.ws.open("home");
    const pull = linesOn(page).locator(".work-pr");
    await expect(pull).toHaveText(/^Pull request #482 \d failed$/);
    await expect(pull).toHaveAttribute("data-sure", "true");
    expect(await violations(page)).toEqual([]);
    await clickOn(pull);
    await expect(prTab(page)).toHaveAttribute("aria-selected", "true");
    await between.ws.open("projects", "project", pulls.desk.project, "page");
    await expect(
      page.getByRole("button", { name: /^Pull request/ }),
    ).toContainText("#482");
  },
);

pullTest(
  "work_list_asks_for_six: the others show what is remembered, and when that was",
  async ({ pulls: begin }) => {
    const pulls = await begin();
    const { page, between } = pulls;
    const { ws } = between;
    const channel_id = (await ws.call("channel.list", {})).items[0]
      ?.id as string;
    for (let at = 1; at <= 7; at++)
      await ws.call("project.create", {
        agent_reading: false,
        channel_id,
        name: `Project ${at}`,
        workspace: { kind: "folder", path: await ws.folder(`folder-${at}`) },
      });
    const old = Date.now() - 47 * MINUTE;
    const { state: _, ...known } = failedOnes() as PrRead & { state: "read" };
    remembers(pulls, {
      ...known,
      freshness: { ...known.freshness, read_at: old },
    });
    pulls.status = failedOnes;
    await ws.open("home");
    await expect(linesOn(page)).toHaveCount(8);
    await expect(linesOn(page).locator(".work-pr[data-sure]")).toHaveCount(6);
    const rest = linesOn(page).locator(".work-pr:not([data-sure])");
    await expect(rest).toHaveCount(2);
    await expect(rest.first()).toContainText(/failed (yesterday )?at \d/);
    const watched = between.calls
      .filter(({ method }) => method === "pr.watch")
      .map(({ params }) => params.folder_id);
    expect(new Set(watched).size).toBe(6);
  },
);

pullTest(
  "age_is_shown: numbers from a while ago say so, and what nobody has read is no zero",
  async ({ pulls: begin }) => {
    const pulls = await begin();
    const { page, between } = pulls;
    let changes: object = { state: "not_read" };
    between.changed = (method, result) =>
      method === "work.overview"
        ? {
            items: (result as WorkOverview).items.map((item) => ({
              ...item,
              changes,
            })),
          }
        : result;
    await between.ws.open("home");
    const said = changesOf(linesOn(page));
    await expect(said).toHaveText("Not checked yet");
    changes = {
      state: "read",
      branch: "main",
      files: 4,
      added: 1200,
      removed: 7,
      uncommitted: 0,
      is_all: false,
      read_at: Date.now() - 9 * MINUTE,
    };
    await between.ws.open("projects");
    await expect(said).toHaveText("4 files or more+1,200−79 min ago");
    changes = { state: "unknown", code: "diff_timeout" };
    await between.ws.open("home");
    await expect(said).toHaveText("Changes unknown");
  },
);
