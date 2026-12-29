// "Commit and open a pull request": what a coding tool is asked for once its changes
// are good. The tool is the stand-in of the engine's own tests, and says what it was
// started with.

import type { CodingRun } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { changeOf, drawerOf, put, toggle } from "./drawer.ts";
import {
  changeOfTwo,
  finishes,
  gotBy,
  listIn,
  nextOf,
  panelOf,
  send,
  wordsOf,
} from "./reviews.ts";
import { installTool, Run, startRun } from "./tools.ts";
import {
  checkout,
  expect,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const COMMIT = "Commit and open a pull request";

const buttonIn = (page: Page) =>
  drawerOf(page).getByRole("button", { name: COMMIT, exact: true });
const lookAt = (page: Page) =>
  page.getByRole("dialog", { name: COMMIT, exact: true });

async function look(ws: Workspace, desk: Desk) {
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await expect(changeOf(desk.page, "cart.ts")).toBeVisible();
}

test("commit_request_preview: the text is read first, can be changed, and goes to the tool that is there", async ({
  ws,
}) => {
  const { desk, made } = await changeOfTwo(ws);
  const { page } = desk;
  await installTool(ws);
  const run = await startRun(ws, desk.project);
  await run.works();
  await finishes(run);
  await expect.poll(() => run.state()).toBe("done");
  await look(ws, desk);
  const button = buttonIn(page);
  await expect(button).toHaveAccessibleDescription(
    "Claude Code does it. You see the text first.",
  );
  await button.click();
  const dialog = lookAt(page);
  const field = dialog.getByRole("textbox");
  await expect(field).toBeFocused();
  const branch = (await git(made, "branch", "--show-current")).trim();
  await expect(field).toHaveValue(
    new RegExp(
      `^Commit the changes in this folder and open a pull request\\.[^]*Push the branch \`${branch}\`, and open the pull request against \`main\``,
    ),
  );
  expect(await violations(page)).toEqual([]);

  // Escape, and nothing has gone.
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(button).toBeFocused();
  expect(await run.state()).toBe("done");
  const { sends } = await ws.call("review.list", {
    workspace_id: (await ws.call("project.get", { id: desk.project })).workspace
      .id,
  });
  expect(sends).toEqual([]);

  // With a word of the user's own, it goes on in the conversation that there is.
  await button.click();
  await expect(field).toBeFocused();
  await page.keyboard.press("Meta+ArrowDown");
  await page.keyboard.type("\n- The ticket is ABC-412.");
  await expect.poll(() => wordsOf(dialog)).toContain("from Goober");
  await send(dialog);
  await expect(desk.toast).toContainText("Sent to Claude Code.");
  const next = await nextOf(ws, run);
  const got = await gotBy(ws, next);
  expect(got).toContain(`Push the branch \`${branch}\``);
  expect(got).toMatch(
    /pull request at the end\.\n- The ticket is ABC-412\.\s*$/,
  );
  // The user is where they were, with the changes in sight.
  await expect(changeOf(page, "cart.ts")).toBeVisible();
});

test("commit_request_waits: while the tool works it waits where it can be cancelled, and is asked for once", async ({
  ws,
}) => {
  const { desk } = await changeOfTwo(ws);
  const { page } = desk;
  await installTool(ws);
  const run = await startRun(ws, desk.project);
  await run.works();
  await look(ws, desk);
  await buttonIn(page).click();
  await send(lookAt(page), "Send when it has finished");
  const waits = listIn(page).getByRole("status");
  await expect(waits.locator("p")).toHaveText(
    "Your text goes when Claude Code has finished.",
  );
  await expect(buttonIn(page)).toHaveCount(0);
  await waits.getByRole("button", { name: "Cancel" }).click();
  await expect(buttonIn(page)).toBeVisible();

  await buttonIn(page).click();
  await send(lookAt(page), "Send when it has finished");
  await expect(waits).toHaveCount(1);
  await finishes(run);
  const next = await nextOf(ws, run);
  expect(await gotBy(ws, next)).toContain("open a pull request");
  await expect(waits).toHaveCount(0);
});

test("commit_button_review_end: once every file is viewed it is there, and with nobody at work a new tool begins with it", async ({
  ws,
}) => {
  const { desk } = await changeOfTwo(ws);
  const { page } = desk;
  await installTool(ws);
  await look(ws, desk);
  await changeOf(page, "card.ts").click();
  const acts = page.locator(".view-acts");
  const above = acts.getByRole("button", { name: COMMIT, exact: true });
  await expect(panelOf(page, "card.ts")).toBeVisible();
  await expect(above).toHaveCount(0);
  await acts.getByRole("button", { name: /^Viewed, next file/ }).click();
  await expect(panelOf(page, "cart.ts")).toBeVisible();
  await acts.getByRole("button", { name: /^Mark as viewed/ }).click();
  await expect(acts).toContainText("All files are viewed");
  // The drawer has it already, and without the drawer it is here.
  await expect(buttonIn(page)).toBeVisible();
  await expect(above).toBeHidden();
  await toggle(desk);
  await expect(above).toBeVisible();
  // In a narrow pane all of the buttons are still there.
  await toSize(ws, 900, 700);
  const cut = await acts.evaluate((all) => {
    const { right } = (all.parentElement as Element).getBoundingClientRect();
    return [...all.children].filter(
      (it) => it.getBoundingClientRect().right > right,
    ).length;
  });
  expect(cut).toBe(0);
  await above.click();
  const dialog = lookAt(page);
  await expect(dialog).toContainText(
    "Goober starts Claude Code in this folder, with this.",
  );
  await send(dialog);
  let run: CodingRun | undefined;
  await expect
    .poll(async () => {
      const params = { project_id: desk.project };
      [run] = (await ws.call("coding_run.list", params)).items;
      return typeof run?.terminal_id;
    })
    .toBe("string");
  const begun = await new Run(ws, run as CodingRun).ready();
  expect(await gotBy(ws, begun)).toContain("open a pull request");
});

test("commit_button_off: without changes it isn't there, and without a branch the drawer says why", async ({
  ws,
}) => {
  const { margo } = await ws.onboard();
  const shop = await checkout(ws, "shop");
  await git(shop, "checkout", "-q", "--detach");
  const { project } = await ws.project([margo]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  const desk = new Desk(ws, project, session);
  const { page } = desk;
  await desk.show();
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const part = page.locator(".review-commit");
  await expect(drawerOf(page)).toContainText("Nothing has changed");
  await expect(part).toHaveCount(0);
  await put(shop, "note.txt", "A note\n");
  await expect(changeOf(page, "note.txt")).toBeVisible();
  await expect(part).toHaveText(
    "The folder isn't on a branch, so there is nothing to push.",
  );
  await expect(part.getByRole("button")).toHaveCount(0);
});
