// The drawer beside the tabs of a session, with real folders and repositories in
// the real engine.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Drawer } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { quietShell } from "./terminals.ts";
import {
  checkout,
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const TOGGLE = "Alt+Meta+KeyB";

const drawerOf = (page: Page): Locator =>
  page.getByRole("region", { name: "Files and changes" });
const buttonOf = (page: Page): Locator =>
  page.getByRole("button", { name: "Files and changes", exact: true });
const edgeOf = (page: Page): Locator =>
  page.getByRole("separator", { name: "Width of files and changes" });
const widthOf = async (page: Page): Promise<number> =>
  Math.round((await drawerOf(page).boundingBox())?.width ?? 0);

const storedIn = async (desk: Desk): Promise<Drawer | null> =>
  (await desk.stored()).drawer;

/** A session of a project that has a branch and a folder of its own. */
async function onBranch(ws: Workspace): Promise<{ desk: Desk; made: string }> {
  await quietShell(ws.goober);
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  const main = await checkout(ws, "shop");
  const { repository } = await ws.call("repository.add", { main_path: main });
  const { id: project } = await ws.call("project.create", {
    channel_id: channel,
    name: "Gift cards",
    workspace: {
      kind: "worktree",
      repository_id: repository.id,
      setup: "run",
    },
  });
  const get = () => ws.call("project.get", { id: project });
  await expect.poll(async () => (await get()).workspace.state).toBe("ready");
  const { path } = (await get()).workspace;
  if (path === null || path === "purged") throw new Error("it has no folder");
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  const desk = new Desk(ws, project, session);
  await desk.show();
  return { desk, made: path.text };
}

/** Writes each size that it is told into a file, and the first one too. */
const COUNTS_SIZES = `
$| = 1;
my $file = "$ENV{HOME}/sizes";
sub note { open(my $to, '>>', $file) or die; print $to scalar(\`stty size\`); close $to }
$SIG{WINCH} = \\&note;
note();
print "up";
sleep 60 while 1;
`;
const sizesIn = (desk: Desk): string[] => {
  const path = join(desk.ws.goober.dir, "home/sizes");
  if (!existsSync(path)) return [];
  return readFileSync(path, "utf8").trim().split("\n");
};

test("drawer_state_per_session: each session has its own, also after a restart", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const other = await desk.another("Refunds");
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await expect(buttonOf(page)).toHaveAttribute("aria-expanded", "false");
  await expect(drawerOf(page)).toHaveCount(0);

  await buttonOf(page).click();
  await expect(drawerOf(page)).toBeVisible();
  await edgeOf(page).focus();
  for (let step = 0; step < 4; step++) await desk.press("ArrowLeft");
  await expect(edgeOf(page)).toHaveAttribute("aria-valuenow", "420");
  await expect
    .poll(() => storedIn(desk))
    .toMatchObject({ open: true, width: 420 });

  await other.show();
  await expect(drawerOf(page)).toHaveCount(0);
  expect(await storedIn(other)).toMatchObject({ open: false, width: 340 });

  await desk.show();
  await expect(drawerOf(page)).toBeVisible();
  expect(await widthOf(page)).toBe(420);

  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(drawerOf(desk.page)).toBeVisible();
  expect(await widthOf(desk.page)).toBe(420);
  await other.show();
  await expect(buttonOf(desk.page)).toBeVisible();
  await expect(drawerOf(desk.page)).toHaveCount(0);
});

test("files_header: the folder of the project, its branch, and who shares it", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.press(TOGGLE);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("Branch goober/gift-cards");
  await expect(drawer).toContainText("Gift cards in ");
  await expect(drawer).toContainText(made);
  // Nobody else is there.
  await expect(drawer).not.toContainText("Shared");

  const other = await desk.another("Refunds");
  await expect(drawer).toContainText("Shared by 2 sessions");
  await expect(drawer.getByTitle(/works in this folder/)).toHaveAttribute(
    "title",
    /Every session of .*Gift cards.* sees the same files and changes/,
  );
  await other.show();
  await desk.press(TOGGLE);
  await expect(drawer).toContainText("Branch goober/gift-cards");
  await expect(drawer).toContainText("Shared by 2 sessions");
});

test("files_header: a folder of the user's own says that it isn't isolated", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await toSize(ws, 1440, 900);
  await desk.press(TOGGLE);
  const drawer = drawerOf(desk.page);
  await expect(drawer).toContainText("Folder, not isolated");
  await expect(drawer).toContainText(/checkout in .*\/shop/);
  // Where there is no project there is no drawer, and no button for one.
  await ws.open("home");
  await expect(buttonOf(desk.page)).toHaveCount(0);
  await ws.open("projects", "new-in", desk.project);
  await expect(buttonOf(desk.page)).toHaveCount(0);
});

test("drawer_one_resize: a program hears of the drawer once, when its width is settled", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.terminalBy("Meta+t");
  await desk.script("sizes.pl", COUNTS_SIZES);
  await desk.type("clear; exec perl ~/sizes.pl");
  await desk.reads(/^up/m);
  expect(sizesIn(desk)).toHaveLength(1);

  await desk.press(TOGGLE);
  await expect.poll(() => sizesIn(desk).length).toBe(2);

  const edge = await edgeOf(page).boundingBox();
  if (edge === null) throw new Error("it has no edge");
  const x = edge.x + edge.width / 2;
  await page.mouse.move(x, edge.y + 200);
  await page.mouse.down();
  for (let step = 1; step <= 40; step++) {
    await page.mouse.move(x - 3 * step, edge.y + 200);
    // The page has drawn it by then.
    await page.evaluate(() => new Promise(requestAnimationFrame));
  }
  await expect.poll(() => widthOf(page)).toBe(460);
  expect((await storedIn(desk))?.width).toBe(340);
  // The hand rests, for much longer than the app waits until a size has settled.
  await page.waitForTimeout(600);
  expect(sizesIn(desk)).toHaveLength(2);
  await page.mouse.up();
  await expect.poll(() => sizesIn(desk).length).toBe(3);
  await expect.poll(async () => (await storedIn(desk))?.width).toBe(460);

  await desk.press(TOGGLE);
  await expect(drawerOf(page)).toHaveCount(0);
  await expect.poll(() => sizesIn(desk).length).toBe(4);
  expect(sizesIn(desk)[3]).toBe(sizesIn(desk)[0]);
});

test("drawer_width: by keys and back, and never wider than there is room", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.press(TOGGLE);
  const edge = edgeOf(page);
  await edge.focus();
  await desk.press("ArrowLeft", "ArrowLeft", "ArrowRight");
  await expect(edge).toHaveAttribute("aria-valuenow", "360");
  await desk.press("Escape");
  await expect(edge).toHaveAttribute("aria-valuenow", "340");
  await expect(drawerOf(page)).toBeVisible();
  await desk.press("Shift+ArrowRight");
  await expect(edge).toHaveAttribute("aria-valuenow", "280");
  await expect.poll(async () => (await storedIn(desk))?.width).toBe(280);
  await edge.dblclick();
  await expect(edge).toHaveAttribute("aria-valuenow", "340");
  await expect.poll(async () => (await storedIn(desk))?.width).toBe(340);

  // The work area keeps what two panes need, and the width is not forgotten.
  for (let step = 0; step < 4; step++) await desk.press("Shift+ArrowLeft");
  const most = Number(await edge.getAttribute("aria-valuemax"));
  await expect(edge).toHaveAttribute("aria-valuenow", String(most));
  await expect.poll(async () => (await storedIn(desk))?.width).toBe(most);
  const area = await page.locator(".work-area").boundingBox();
  expect(area?.width).toBeGreaterThanOrEqual(640);
});

test("drawer_narrow_overlay: it lies over the tabs, and nothing below it moves", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+t");
  await toSize(ws, 800, 600);
  const before = JSON.stringify(await desk.stored());
  const area = page.locator(".work-area");
  const room = await area.boundingBox();

  await desk.press(TOGGLE);
  const drawer = drawerOf(page);
  await expect(drawer).toBeVisible();
  expect(await area.boundingBox()).toEqual(room);
  await expect(drawer).toBeFocused();
  await desk.press("Escape");
  await expect(drawer).toHaveCount(0);
  // The keyboard is where it was.
  await expect(desk.inUse).toHaveCount(1);
  expect(JSON.stringify(await desk.stored())).toBe(before);

  // Whoever goes on beside it sees everything again.
  await buttonOf(page).click();
  await expect(drawer).toBeVisible();
  await page.mouse.click((room?.x ?? 0) + 60, (room?.y ?? 0) + 300);
  await expect(drawer).toHaveCount(0);
  expect(JSON.stringify(await desk.stored())).toBe(before);

  // Another session, and this one again: it isn't in the way of either.
  await desk.press(TOGGLE);
  await expect(drawer).toBeVisible();
  const other = await desk.another("Refunds");
  await other.show();
  await expect(drawer).toHaveCount(0);
  await desk.show();
  await expect(buttonOf(page)).toHaveAttribute("aria-expanded", "false");

  // One that is open for good is out of the way while there is no room for it.
  await toSize(ws, 1440, 900);
  await desk.press(TOGGLE);
  await expect.poll(async () => (await storedIn(desk))?.open).toBe(true);
  await toSize(ws, 800, 600);
  await expect(drawer).toHaveCount(0);
  await toSize(ws, 1440, 900);
  await expect(drawer).toBeVisible();
});

test("a11y: the drawer has the keyboard only when the user opened it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await desk.press(TOGGLE);
  const has = () =>
    drawerOf(page).evaluate((it) => it.contains(document.activeElement));
  await expect.poll(has).toBe(true);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  await buttonOf(page).click();
  await expect(drawerOf(page)).toHaveCount(0);

  // The same key closes it, and the keyboard goes back to where it was.
  await desk.tab("Payment step").click();
  await desk.terminalBy("Meta+t");
  await desk.press(TOGGLE);
  await expect.poll(has).toBe(true);
  await desk.press(TOGGLE);
  await expect(drawerOf(page)).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);

  // Another window opens it. Whoever writes in the terminal goes on.
  await expect.poll(async () => (await storedIn(desk))?.open).toBe(false);
  const { layout, version, drawer } = await desk.stored();
  if (drawer === null) throw new Error("a session has a drawer");
  await ws.call("work_layout.set", {
    place: desk.place,
    layout,
    drawer: { ...drawer, open: true },
    base_version: version,
  });
  await expect(drawerOf(page)).toBeVisible();
  await expect(desk.inUse).toHaveCount(1);
});
