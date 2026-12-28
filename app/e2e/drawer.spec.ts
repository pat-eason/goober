// The drawer beside the tabs of a session, with real folders and repositories in
// the real engine.

import { existsSync, readFileSync } from "node:fs";
import { rm, symlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { watchCopies } from "./copies.ts";
import { Desk } from "./desk.ts";
import {
  buttonOf,
  changeOf,
  changesIn,
  drawerOf,
  edgeOf,
  fileOf,
  onBranch,
  partOf,
  put,
  saidOf,
  storedIn,
  toggle,
  treeIn,
  watchedByApp,
  widthOf,
} from "./drawer.ts";
import {
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
} from "./workspace.ts";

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
  const { desk } = await onBranch(ws);
  const other = await desk.another("Refunds");
  const { page } = desk;
  const compared = () => drawerOf(ws.page).getByLabel("Compared with");
  await toSize(ws, 1440, 900);
  await expect(buttonOf(page)).toHaveAttribute("aria-expanded", "false");
  await expect(drawerOf(page)).toHaveCount(0);

  await buttonOf(page).click();
  await compared().selectOption("uncommitted");
  await edgeOf(page).focus();
  for (let step = 0; step < 4; step++) await desk.press("ArrowLeft");
  await expect(edgeOf(page)).toHaveAttribute("aria-valuenow", "420");
  await expect
    .poll(() => storedIn(desk))
    .toMatchObject({
      open: true,
      width: 420,
      part: "changes",
      compare: "uncommitted",
    });

  await other.show();
  await expect(drawerOf(page)).toHaveCount(0);
  expect(await storedIn(other)).toMatchObject({ open: false, width: 340 });

  await desk.show();
  await expect(drawerOf(page)).toBeVisible();
  expect(await widthOf(page)).toBe(420);

  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(compared()).toHaveValue("uncommitted");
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
  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("Branch goober/gift-cards");
  await expect(drawer.locator(".drawer-about .cut")).toHaveAttribute(
    "title",
    `goober/gift-cards\nFolder: ${made}`,
  );
  // It is one line, however long all of that is.
  const about = await drawer.locator(".drawer-about").boundingBox();
  expect(about?.height).toBeLessThan(44);
  // Nobody else is there.
  await expect(drawer).not.toContainText("shared");

  // What goes into a command somewhere else, as it is.
  const copies = await watchCopies(page);
  await drawer.getByRole("button", { name: /Copy the name/ }).click();
  await expect(drawer.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(await copies()).toEqual(["goober/gift-cards"]);

  const other = await desk.another("Refunds");
  await expect(drawer).toContainText("shared by 2 sessions");
  await expect(drawer.getByTitle(/works in this folder/)).toHaveAttribute(
    "title",
    /Every session of .*Gift cards.* sees the same files and changes/,
  );
  await other.show();
  await toggle(desk);
  await expect(drawer).toContainText("Branch goober/gift-cards");
  await expect(drawer).toContainText("shared by 2 sessions");
});

test("files_header: a folder of the user's own says that it isn't isolated", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(desk.page);
  await expect(drawer).toContainText(/\/shop/);
  await expect(drawer).toContainText("Not isolated");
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

  await toggle(desk);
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

  await toggle(desk);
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
  await toggle(desk);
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

  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toBeVisible();
  expect(await area.boundingBox()).toEqual(room);
  await expect(drawer.getByRole("tab", { selected: true })).toBeFocused();
  await desk.press("Escape");
  await expect(drawer).toHaveCount(0);
  // The keyboard is where it was.
  await expect(desk.inUse).toHaveCount(1);
  expect(JSON.stringify(await desk.stored())).toBe(before);

  // The button that has opened it closes it as well.
  await buttonOf(page).click();
  await expect(drawer).toBeVisible();
  await buttonOf(page).click();
  await expect(drawer).toHaveCount(0);

  // Whoever goes on beside it sees everything again.
  await buttonOf(page).click();
  await expect(drawer).toBeVisible();
  await page.mouse.click((room?.x ?? 0) + 60, (room?.y ?? 0) + 300);
  await expect(drawer).toHaveCount(0);
  expect(JSON.stringify(await desk.stored())).toBe(before);

  // Another session, and this one again: it isn't in the way of either.
  await toggle(desk);
  await expect(drawer).toBeVisible();
  const other = await desk.another("Refunds");
  await other.show();
  await expect(drawer).toHaveCount(0);
  await desk.show();
  await expect(buttonOf(page)).toHaveAttribute("aria-expanded", "false");

  // Whoever makes it narrow and presses the keys at once, before anything of it
  // was drawn, gets the same.
  await toSize(ws, 1440, 900);
  const row = page.locator(".beside");
  await expect
    .poll(async () => (await row.boundingBox())?.width)
    .toBeGreaterThan(900);
  await row.evaluate((it) => {
    it.style.flex = "none";
    it.style.width = "700px";
    const keys = { key: "b", code: "KeyB", altKey: true, metaKey: true };
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { ...keys, bubbles: true }),
    );
  });
  await expect(drawer).toBeVisible();
  await desk.press("Escape");
  await expect(drawer).toHaveCount(0);
  expect(JSON.stringify(await desk.stored())).toBe(before);
  await row.evaluate((it) => it.removeAttribute("style"));

  // One that is open for good is out of the way while there is no room for it.
  await toggle(desk);
  await expect.poll(async () => (await storedIn(desk))?.open).toBe(true);
  await toSize(ws, 800, 600);
  await expect(drawer).toHaveCount(0);
  await toSize(ws, 1440, 900);
  await expect(drawer).toBeVisible();
});

/** What git says about it: for each path the lines that came and went. */
async function countedByGit(folder: string, commit: string) {
  const said = await git(folder, "diff", "--no-renames", "--numstat", commit);
  return said.split("\n").map((line) => {
    const [added, removed, path] = line.split("\t");
    return { path, added: Number(added), removed: Number(removed) };
  });
}

/** What the drawer says of every file, one line for each. */
const listOf = (page: Page): Promise<string[]> => saidOf(changesIn(page));

test("changes_picker: both comparisons have the files and lines that git has", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, "src/cart.ts", "a\nb\nc\nd\n");
    await put(main, "src/old.ts", "gone\nsoon\n");
    await put(main, "local.toml", "port = 1\n");
    await git(main, "add", "src", "local.toml");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  const base = await git(made, "rev-parse", "HEAD");
  // One file is in a commit of the branch, and the others aren't yet.
  await put(made, "src/cart.ts", "a\nB\nc\nd\ne\nf\n");
  await git(made, "commit", "-q", "-a", "-m", "Cart");
  await put(made, "page.txt", "two\nthree\n");
  await rm(join(made, "src/old.ts"));
  await put(made, "docs/new\u202etxt.md", "1\n2\n3\n");
  await put(made, "local.toml", "port = 2\n");
  await git(made, "update-index", "--skip-worktree", "local.toml");

  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(page);
  const picker = drawer.getByLabel("Compared with");
  await expect(drawer).toContainText("4 files changed");
  await expect(picker).toHaveValue("since_base");
  await expect(partOf(page, "Changes")).toContainText("4");
  await expect(drawer.getByTitle(`Commit ${base}`)).toContainText(
    base.slice(0, 7),
  );
  const fresh = "new<U+202E>txt.md, in docs, New, 3 added, not viewed";
  const hidden = "local.toml, Hidden from git";
  const said = (path: string, added: number, removed: number) => {
    const at = path.lastIndexOf("/");
    return [
      path.slice(at + 1),
      ...(at < 0 ? [] : [`in ${path.slice(0, at)}`]),
      ...(path.endsWith("old.ts") ? ["Deleted"] : []),
      ...(added > 0 ? [`${added} added`] : []),
      ...(removed > 0 ? [`${removed} removed`] : []),
      "not viewed",
    ].join(", ");
  };
  const byGit = await countedByGit(made, base);
  expect(byGit).toHaveLength(3);
  const all = byGit.map((it) => said(it.path ?? "", it.added, it.removed));
  expect((await listOf(page)).sort()).toEqual([...all, fresh, hidden].sort());
  // It is the last one, and says that nobody knows more.
  await expect(changesIn(page).last()).toHaveAccessibleName(hidden);
  await expect(drawer).toContainText("1 more file is hidden from git");
  const sum = (of: "added" | "removed") =>
    byGit.reduce((sum, it) => sum + it[of], 0);
  await expect(drawer).toContainText(`+${sum("added") + 3}−${sum("removed")}`);

  await picker.selectOption("uncommitted");
  await expect(drawer).toContainText("3 files changed");
  const head = await git(made, "rev-parse", "HEAD");
  await expect(drawer.getByTitle(`Commit ${head}`)).toBeVisible();
  const now = (await countedByGit(made, head)).map((it) =>
    said(it.path ?? "", it.added, it.removed),
  );
  expect(now).toHaveLength(2);
  expect((await listOf(page)).sort()).toEqual([...now, fresh, hidden].sort());
  await expect
    .poll(async () => (await storedIn(desk))?.compare)
    .toBe("uncommitted");
});

test("viewed_count: a tick is for the contents that were there", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  for (const name of ["a.txt", "b.txt", "c.txt"]) await put(made, name, "1\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("0 of 3 viewed");

  // With the keys, and with the mouse.
  await desk.press("ArrowDown", "ArrowDown", "Space");
  await expect(drawer).toContainText("1 of 3 viewed");
  await expect(changeOf(page, "b.txt")).toHaveAccessibleName(/, viewed$/);
  await changeOf(page, "a.txt").locator(".change-tick").click();
  await expect(drawer).toContainText("2 of 3 viewed");

  await put(made, "a.txt", "1\n2\n");
  await expect(changeOf(page, "a.txt")).toContainText(
    "Changed since you viewed it",
  );
  await expect(drawer).toContainText("1 of 3 viewed");
  // It is about the contents, so with the old ones it is as viewed as it was.
  await put(made, "a.txt", "1\n");
  await expect(drawer).toContainText("2 of 3 viewed");
  await changeOf(page, "a.txt").locator(".change-tick").click();
  await expect(drawer).toContainText("1 of 3 viewed");

  // The folder is the project's, and so are the marks.
  const other = await desk.another("Refunds");
  await other.show();
  await toggle(desk);
  await expect(drawer).toContainText("1 of 3 viewed");
  await expect(drawer).toContainText("3 files changed");
});

test("viewed_follows: a tick from another window shows up by itself", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page, project } = desk;
  for (const name of ["a.txt", "b.txt", "c.txt"]) await put(made, name, "1\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("0 of 3 viewed");

  const { workspace } = await ws.call("project.get", { id: project });
  const file = (path: string) => ({ workspace_id: workspace.id, path });
  const view = async (path: string) => {
    const compare = "uncommitted";
    const diff = await ws.call("files.diff", { ...file(path), compare });
    const content_id = diff.content_id ?? "";
    await ws.call("files.mark_viewed", { ...file(path), content_id });
  };
  await view("b.txt");
  await expect(drawer).toContainText("1 of 3 viewed");
  await expect(changeOf(page, "b.txt")).toHaveAccessibleName(/, viewed$/);

  // Both at once, and one takes back what the other has viewed.
  await changeOf(page, "a.txt").locator(".change-tick").click();
  await Promise.all([
    view("c.txt"),
    ws.call("files.unmark_viewed", file("b.txt")),
  ]);
  await expect(changeOf(page, "b.txt")).toHaveAccessibleName(/, not viewed$/);
  await expect(changeOf(page, "c.txt")).toHaveAccessibleName(/, viewed$/);
  await expect(changeOf(page, "a.txt")).toHaveAccessibleName(/, viewed$/);
  await expect(drawer).toContainText("2 of 3 viewed");
});

test("drawer_shared_folder: what changes shows up by itself, in every session", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("Nothing has changed");
  await put(made, "src/deep/new.ts", "1\n");
  await expect(changeOf(page, "new.ts, in src/deep, New")).toBeVisible();
  await expect(drawer).toContainText("1 file changed");

  const other = await desk.another("Refunds");
  await other.show();
  await toggle(desk);
  await expect(changeOf(page, "new.ts, in src/deep, New")).toBeVisible();
  await rm(join(made, "src"), { recursive: true });
  await expect(drawer).toContainText("Nothing has changed");
  expect(await drawer.textContent()).not.toMatch(/this session/i);
});

test("ignored_not_listed: whichever way git was told, and the drawer says so", async ({
  ws,
}) => {
  const { desk, made, main } = await onBranch(ws);
  const { page } = desk;
  const excludes = join(await ws.folder("settings"), "excludes");
  await writeFile(excludes, "by-me.log\n");
  await git(main, "config", "core.excludesFile", excludes);
  await put(main, ".git/info/exclude", "by-info.log\n");
  await put(made, "src/.gitignore", "by-folder.log\n");
  for (const name of ["by-me.log", "by-info.log", "src/by-folder.log"])
    await put(made, name, "1\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const drawer = drawerOf(page);
  await expect(drawer).toContainText("1 file changed");
  await expect(drawer).toContainText("Files that git ignores aren't listed.");
  expect(await listOf(page)).toEqual([
    ".gitignore, in src, New, 1 added, not viewed",
  ]);
  // From there one click leads to all of them.
  await page.getByRole("button", { name: "Show them in Files" }).click();
  await fileOf(page, "src").click();
  for (const name of ["by-me.log", "by-info.log", "by-folder.log"])
    await expect(fileOf(page, `${name}, Ignored`)).toBeVisible();
});

test("files_tree_marks: folder by folder, with what git says in words", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, "src/lib/deep.ts", "1\n");
    await put(main, "src/main.ts", "1\n");
    await put(main, "docs/a.md", "1\n");
    await git(main, "add", "src", "docs");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  await put(made, "src/lib/deep.ts", "2\n");
  await put(made, "added.ts", "1\n");
  await git(made, "add", "added.ts");
  await put(made, "photo\u202egnp.exe", "1\n");
  await put(made, ".env.local", "A=1\n");
  await put(made, "node_modules/x/index.js", "1\n");
  await symlink("docs/a.md", join(made, "link.md"));

  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  const top = [
    "docs",
    "src, Something in it has changed",
    ".env.local, May contain secrets, New",
    ".gitignore",
    "added.ts, Added",
    "link.md, Link, New",
    "page.txt",
    "photo<U+202E>gnp.exe, New",
  ];
  await expect.poll(() => treeIn(page)).toEqual(top);
  await expect(fileOf(page, "photo")).toHaveText(/photo<U\+202E>gnp\.exe/);
  // No two signs of a name are drawn as one, such as the "-<" in "a-<U+202E>".
  await expect(fileOf(page, "photo").locator(".cut")).toHaveCSS(
    "font-variant-ligatures",
    "none",
  );

  // One folder at a time, with the mouse and with the keys.
  await fileOf(page, "src").click();
  await expect
    .poll(() => treeIn(page))
    .toEqual([
      ...top.slice(0, 2),
      "  lib, Something in it has changed",
      "  main.ts",
      ...top.slice(2),
    ]);
  await desk.press("ArrowRight");
  await expect(fileOf(page, "lib")).toHaveAttribute("aria-selected", "true");
  await desk.press("ArrowRight");
  await expect(fileOf(page, "deep.ts, Changed")).toBeVisible();
  await desk.press("ArrowRight", "ArrowLeft", "ArrowLeft");
  await expect(fileOf(page, "deep.ts")).toHaveCount(0);
  await desk.press("ArrowLeft", "ArrowLeft");
  await expect.poll(() => treeIn(page)).toEqual(top);
  // Letters lead to a name.
  await desk.press("p", "a");
  await expect(fileOf(page, "page.txt")).toHaveAttribute(
    "aria-selected",
    "true",
  );

  // What git ignores is there for whoever asks, and git's own folder never is.
  await page.getByLabel("Show files that git ignores").check();
  await expect
    .poll(() => treeIn(page))
    .toEqual(["docs", "node_modules, Ignored", ...top.slice(1)]);

  // It is as new as the folder.
  await rm(join(made, "docs"), { recursive: true });
  await expect(fileOf(page, "docs")).toHaveCount(0);
  await put(made, "zebra.txt", "1\n");
  await expect(fileOf(page, "zebra.txt, New")).toBeVisible();
});

test("drawer_not_a_mode: it is beside the work, which stays as it is", async ({
  ws,
}) => {
  const { desk } = await onBranch(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  const bar = page.getByRole("banner");
  const before = await desk.drawn();
  await toggle(desk);
  await expect(drawerOf(page)).toBeVisible();
  for (const name of ["Files", "Changes"] as const) {
    await partOf(page, name).click();
    await expect(partOf(page, name)).toHaveAttribute("aria-selected", "true");
    expect(await desk.drawn()).toBe(before);
  }
  // One button opens it, and nothing up there turns the screen into another.
  const buttons = bar.getByRole("button");
  await expect(buttons).toHaveCount(1);
  await expect(buttons).toHaveAccessibleName("Files and changes");
  for (const role of ["tab", "radio", "switch"] as const)
    await expect(bar.getByRole(role)).toHaveCount(0);
});

test("first_opening: changes come first, and files where there is no git", async ({
  ws,
}) => {
  const { desk } = await onBranch(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await expect(partOf(page, "Changes")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect
    .poll(() => storedIn(desk))
    .toMatchObject({
      open: true,
      part: "changes",
      compare: "since_base",
    });
  // From then on it is where the user left it.
  await partOf(page, "Files").click();
  await toggle(desk);
  await expect(drawerOf(page)).toHaveCount(0);
  await toggle(desk);
  await expect(partOf(page, "Files")).toHaveAttribute("aria-selected", "true");
  await expect(fileOf(page, "page.txt")).toBeVisible();

  const { items } = await ws.call("agent.list", {});
  const agents = items.map(({ id }) => id);
  const { project } = await ws.project(agents, {
    channel: "Notes",
    project: "Recipes",
    folder: "recipes",
  });
  await put(await ws.folder("recipes"), "soup.md", "Salt.\n");
  const { id } = await ws.call("session.create", {
    project_id: project,
    title: "Soup",
  });
  const other = new Desk(ws, project, id);
  await other.show();
  await toggle(desk);
  await expect(fileOf(page, "soup.md")).toBeVisible();
  await expect(partOf(page, "Files")).toBeFocused();
  await expect(drawerOf(page)).not.toContainText("git");
  // Whoever goes there all the same hears why there is nothing.
  await partOf(page, "Changes").click();
  await expect(drawerOf(page)).toContainText("No git repository");
  await page.getByRole("button", { name: "Look at the files" }).click();
  await expect(fileOf(page, "soup.md")).toBeVisible();
});

test("change_that_nobody_told: it is found all the same, and at once on coming back", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "one.txt", "one\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await expect(changesIn(page)).toHaveCount(1);
  // By then the watch has begun, and it was looked at once more for that.
  await page.waitForTimeout(2_000);
  // The page believes that it is still told. The system can lose a change too.
  const [folder] = await ws.call("workspace.folders", {
    project_id: desk.project,
  });
  const ended = await page.evaluate(
    (workspace_id) => window.goober.invoke("files.unwatch", { workspace_id }),
    (folder as { id: string }).id,
  );
  expect(ended).toHaveProperty("result");
  await page.waitForTimeout(1_000);
  await put(made, "two.txt", "two\n");
  await page.waitForTimeout(3_000);
  await expect(changesIn(page)).toHaveCount(1);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(changesIn(page)).toHaveCount(2, { timeout: 10_000 });
  // Nobody comes back this time, because nobody has left.
  await put(made, "three.txt", "three\n");
  await expect(changesIn(page)).toHaveCount(3);
});

test("watch_visible_only: one folder at most, and only while it is on display", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const projects: string[] = [];
  const [{ channel_id }] = [await ws.call("project.get", { id: desk.project })];
  for (let n = 0; n < 19; n++) {
    const path = await ws.folder(`folder-${n}`);
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id,
      name: `Project ${n}`,
      workspace: { kind: "folder", path },
    });
    projects.push(id);
  }
  const [near, ...far] = projects as [string, ...string[]];
  const spare = far.slice(-2) as [string, string];
  const { id: session } = await ws.call("session.create", {
    project_id: near,
    title: "Next door",
  });
  const other = new Desk(ws, near, session);
  const watched = () => watchedByApp(ws, spare);
  await toSize(ws, 1440, 900);
  expect(await watched()).toBe(0);

  await toggle(desk);
  await expect(drawerOf(page)).toBeVisible();
  await expect.poll(watched).toBe(1);
  await toggle(desk);
  await expect.poll(watched).toBe(0);

  // The other one has its drawer closed.
  await toggle(desk);
  await expect.poll(watched).toBe(1);
  await other.show();
  await expect.poll(watched).toBe(0);
  // From one open drawer to the next there is one watch, for the other folder.
  await toggle(desk);
  await expect.poll(watched).toBe(1);
  await desk.show();
  await expect(drawerOf(page)).toBeVisible();
  await expect.poll(() => watchedByApp(ws, [near, spare[0]])).toBe(1);
  await ws.open("home");
  await expect.poll(watched).toBe(0);
});

test("a11y: both parts are usable without a mouse", async ({ ws }) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "src/a.ts", "1\n");
  await put(made, ".env", "1\n");
  await put(made, ".env.local", "1\n");
  await put(made, "page.txt", "two\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await expect(changesIn(page)).toHaveCount(3);
  await expect(partOf(page, "Changes")).toBeFocused();
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  // To the files and back, into the tree and to what is above it.
  await partOf(page, "Changes").focus();
  await desk.press("ArrowLeft");
  await expect(partOf(page, "Files")).toBeFocused();
  await expect(fileOf(page, "src")).toBeVisible();
  await desk.press("ArrowDown");
  const tree = page.getByRole("tree", { name: "Files" });
  await expect(tree).toBeFocused();
  await desk.press("Enter");
  await expect(fileOf(page, "a.ts, New")).toBeVisible();
  // A screen reader hears of the one that the keys are about.
  const current = await tree.getAttribute("aria-activedescendant");
  await expect(page.locator(`[id="${current}"]`)).toHaveAccessibleName(/^src/);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);
  await tree.focus();
  await desk.press("Shift+Tab", "Space");
  await expect(
    fileOf(page, ".env, May contain secrets, Ignored"),
  ).toBeVisible();
});

test("a11y: the drawer has the keyboard only when the user opened it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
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
  await toggle(desk);
  await expect.poll(has).toBe(true);
  await toggle(desk);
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
