// Files that are opened from the drawer: which tab they get, and what that shows,
// with real folders and repositories in the real engine.

import { execFileSync } from "node:child_process";
import {
  chmod,
  mkdir,
  readdir,
  readFile,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import type { LayoutTab } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { type Desk, tabsIn } from "./desk.ts";
import {
  buttonOf,
  changeOf,
  changesIn,
  drawerOf,
  fileOf,
  onBranch,
  partOf,
  put,
  storedIn,
  toggle,
  watchedByApp,
} from "./drawer.ts";
import {
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
} from "./workspace.ts";

const SESSION = "Payment step, Session";

/** What the tab in front shows of a file. */
const textOf = (page: Page, name: string): Locator =>
  page.getByRole("region", { name: `Text of ${name}`, exact: true });
const diffOf = (page: Page, name: string): Locator =>
  page.getByRole("region", { name: `Changes in ${name}`, exact: true });

/** Its rows as git would write them. Where a part begins, there is a `@`. */
const rowsIn = (panel: Locator): Promise<string[]> =>
  panel.locator(".view-line").evaluateAll((rows) =>
    rows.map((row) => {
      const [sign, text] = [".view-sign", ".view-text"].map(
        (part) => row.querySelector(part)?.textContent,
      );
      return text === undefined ? "@" : `${sign ?? ""}${text}`;
    }),
  );

const numbered = (count: number, word = "line"): string =>
  Array.from({ length: count }, (_, at) => `${word} ${at + 1}\n`).join("");

/** The tab of the file with this path, once the engine has it. */
async function tabOfFile(desk: Desk, path: string): Promise<LayoutTab> {
  let found: LayoutTab | undefined;
  await expect(async () => {
    const { layout, files } = await desk.stored();
    const known = files.find((it) => JSON.stringify(it.path).includes(path));
    found = tabsIn(layout).find(({ ref }) => ref === known?.ref);
    expect(found).toBeDefined();
  }).toPass();
  return found as LayoutTab;
}

/** The names of all files below `folder` that have `text` in them. */
async function filesWith(folder: string, text: string): Promise<string[]> {
  const all = await readdir(folder, { recursive: true, withFileTypes: true });
  const found: string[] = [];
  for (const file of all) {
    if (!file.isFile()) continue;
    const path = join(file.parentPath, file.name);
    const bytes = await readFile(path).catch(() => Buffer.alloc(0));
    if (bytes.includes(text)) found.push(path.slice(folder.length + 1));
  }
  return found;
}

test("file_opens_as_preview_tab: one tab to look at files, and one for each that is kept", async ({
  ws,
}) => {
  const canary = "canary-7c1e55";
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, ".gitignore", "secret-place/\n");
    await put(main, "a.txt", "a\n");
    await put(main, "b.txt", "b\n");
    await git(main, "add", ".gitignore", "a.txt", "b.txt");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  await put(made, "a.txt", "A\n");
  await put(made, `secret-place/${canary}.txt`, "c\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();

  await fileOf(page, "a.txt").click();
  await desk.shows(`${SESSION} [a.txt, File, preview]`);
  await expect.poll(() => rowsIn(textOf(page, "a.txt"))).toEqual(["A"]);
  // The next one takes its place, and it is the same tab.
  const first = await tabOfFile(desk, "a.txt");
  await fileOf(page, "b.txt").click();
  await desk.shows(`${SESSION} [b.txt, File, preview]`);
  await expect.poll(() => rowsIn(textOf(page, "b.txt"))).toEqual(["b"]);
  expect((await tabOfFile(desk, "b.txt")).id).toBe(first.id);

  // To keep one leaves no other tab behind.
  await fileOf(page, "a.txt").dblclick();
  await desk.shows(`${SESSION} [a.txt, File]`);
  expect(await page.evaluate(() => String(getSelection()))).toBe("");
  await fileOf(page, "b.txt").click();
  await desk.shows(`${SESSION} a.txt, File [b.txt, File, preview]`);
  // One that is there comes to the front, and stays kept.
  await fileOf(page, "a.txt").click();
  await desk.shows(`${SESSION} [a.txt, File] b.txt, File, preview`);
  await expect(textOf(page, "a.txt")).toBeVisible();

  // Its row says that it is in front, whichever way it came there.
  const inFront = drawerOf(page).locator('[aria-current="true"] .unseen');
  await expect(inFront).toHaveText(["a.txt, Changed"]);
  await page.getByRole("tab", { name: "b.txt" }).click();
  await expect(inFront).toHaveText(["b.txt"]);
  await page.getByRole("tab", { name: "Payment step" }).click();
  await expect(inFront).toHaveCount(0);
  await page.getByRole("tab", { name: "b.txt" }).click();
  await page.getByRole("tab", { name: "a.txt" }).click();
  await desk.shows(`${SESSION} [a.txt, File] b.txt, File, preview`);

  // The same file from the other list is the same tab, with what has changed.
  await partOf(page, "Changes").click();
  await changeOf(page, "a.txt").click();
  await expect
    .poll(() => rowsIn(diffOf(page, "a.txt")))
    .toEqual(["@", "-a", "+A"]);
  await desk.shows(`${SESSION} [a.txt, File] b.txt, File, preview`);

  // The way back leads to what was there before.
  await page.evaluate(() => history.back());
  await desk.shows(`${SESSION} a.txt, File [b.txt, File, preview]`);

  // The arrangement has an id, and the path is in one row of the engine.
  await partOf(page, "Files").click();
  await page.getByLabel("Show files that git ignores").check();
  await fileOf(page, "secret-place").click();
  await fileOf(page, canary).dblclick();
  await desk.shows(`${SESSION} a.txt, File [${canary}.txt, File]`);
  const { ref } = await tabOfFile(desk, `secret-place/${canary}.txt`);
  await expect.poll(async () => (await storedIn(desk))?.selection).toBe(ref);
  const { layout, drawer } = await desk.stored();
  expect(JSON.stringify({ layout, drawer })).not.toContain(canary);
  const dump = execFileSync("sqlite3", [
    "-readonly",
    join(ws.goober.dir, "goober.db"),
    ".dump",
  ]).toString();
  const rows = dump.split("\n").filter((row) => row.includes(canary));
  expect(rows).toHaveLength(1);
  expect(rows[0]).toMatch(/^INSERT INTO "?content"? /);
  // Nothing that the page or the app writes has it.
  await ws.goober.close();
  const written = await filesWith(ws.goober.dir, canary);
  expect(written.filter((path) => !path.startsWith("goober.db"))).toEqual([]);
});

test("file_opens_as_preview_tab: its own tab can keep it, by a double click or by keys", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "a.txt", "a\n");
  await put(made, "b.txt", "b\n");
  await put(made, "c.txt", "c\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);

  await changeOf(page, "a.txt").click();
  await desk.shows(`${SESSION} [a.txt, File, preview]`);
  await desk.tab("a.txt").dblclick();
  await desk.shows(`${SESSION} [a.txt, File]`);
  await expect
    .poll(async () => (await tabOfFile(desk, "a.txt")).flags?.preview)
    .toBe(false);

  await changeOf(page, "b.txt").click();
  await desk.shows(`${SESSION} a.txt, File [b.txt, File, preview]`);
  await desk.tab("b.txt").click({ button: "right" });
  await expect(desk.menu.getByRole("menuitem").first()).toHaveText("Keep open");
  await desk.press("Enter");
  await desk.shows(`${SESSION} a.txt, File [b.txt, File]`);

  await changeOf(page, "c.txt").click();
  await desk.shows(`${SESSION} a.txt, File b.txt, File [c.txt, File, preview]`);
  // There is nothing to keep of one that stays anyway.
  await desk.tab("b.txt").click({ button: "right" });
  await expect(desk.menu).toBeVisible();
  await expect(desk.menu.getByText("Keep open")).toHaveCount(0);
});

test("drawer_state_per_session: the file that was opened last is found again", async ({
  ws,
}) => {
  const { desk } = await onBranch(ws, async (main) => {
    for (let at = 10; at < 80; at++)
      await put(main, `docs/deep/${at}.md`, "1\n");
    await git(main, "add", "docs");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const other = await desk.another("Refunds");
  const { page } = desk;
  const chosen = () =>
    drawerOf(ws.page).locator('.file[aria-selected="true"] .unseen');
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  await fileOf(page, "docs").click();
  await fileOf(page, "deep").click();
  await expect(fileOf(page, "10.md")).toBeVisible();
  await page.getByRole("tree", { name: "Files" }).focus();
  await desk.press("End", "ArrowUp", "ArrowUp", "ArrowUp");
  const name = (await chosen().textContent()) ?? "";
  expect(name).toMatch(/^\d\d\.md$/);
  await desk.press("Enter");
  await desk.shows(`${SESSION} [${name}, File, preview]`);
  await expect.poll(async () => (await storedIn(desk))?.selection).toBeTruthy();
  const { drawer, files } = await desk.stored();
  expect(files).toMatchObject([
    { ref: drawer?.selection, path: { text: `docs/deep/${name}` } },
  ]);

  // The other one has chosen nothing.
  await other.show();
  await toggle(desk);
  await expect(drawerOf(page)).toBeVisible();
  expect((await storedIn(other))?.selection).toBeNull();

  // The folders that it is in open by themselves, and it is in sight.
  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(chosen()).toHaveText(name);
  await expect(fileOf(desk.page, name)).toBeInViewport();
  await desk.shows(`${SESSION} [${name}, File, preview]`);
  await expect.poll(() => rowsIn(textOf(desk.page, name))).toEqual(["1"]);
});

test("file_tab_keys: from the list to the file and back, without a mouse", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  for (const name of ["a.txt", "b.txt", "c.txt"])
    await put(made, name, `${name}\n${numbered(200)}`);
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await expect(changesIn(page)).toHaveCount(3);
  const list = page.getByRole("listbox", { name: "Changed files" });
  await desk.press("ArrowDown");
  await expect(list).toBeFocused();

  // The arrows choose, and only Return opens. The keyboard stays in the list.
  await desk.press("ArrowDown", "Space");
  await expect(changeOf(page, "b.txt")).toHaveAccessibleName(/, viewed$/);
  await desk.shows(`[${SESSION}]`);
  await desk.press("Enter");
  await desk.shows(`${SESSION} [b.txt, File, preview]`);
  await expect(list).toBeFocused();
  await desk.press("ArrowDown", "Enter");
  await desk.shows(`${SESSION} [c.txt, File, preview]`);
  await expect(diffOf(page, "c.txt")).toBeVisible();
  await expect(list).toBeFocused();
  expect(await violations(page)).toEqual([]);

  // Once more keeps it, and leads to it. There the keys scroll.
  await desk.press("Enter");
  await desk.shows(`${SESSION} [c.txt, File]`);
  const shown = diffOf(page, "c.txt");
  await expect(shown).toBeFocused();
  // Before that there is nothing to scroll.
  await expect.poll(() => rowsIn(shown)).toContain("+line 1");
  await desk.press("End");
  await expect.poll(async () => (await rowsIn(shown)).at(-1)).toBe("+line 200");
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  // It is a tab like the others.
  await desk.press("Meta+w");
  await desk.shows(`[${SESSION}]`);

  // Files are the same, and Space only looks at one.
  await partOf(page, "Files").focus();
  await desk.press("Enter");
  await expect(fileOf(page, ".gitignore")).toBeVisible();
  await desk.press("ArrowDown", "Home", "Space");
  await desk.shows(`${SESSION} [.gitignore, File, preview]`);
  await desk.press("Space");
  await desk.shows(`${SESSION} [.gitignore, File, preview]`);
  await expect(page.getByRole("tree", { name: "Files" })).toBeFocused();
});

test("file_tab_review: from file to file with one key, and all of a file around a change", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws, async (main) => {
    for (const name of ["a.ts", "b.ts"]) await put(main, name, numbered(400));
    await git(main, "add", "a.ts", "b.ts");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  const text = numbered(400)
    .replace("line 50\n", "line fifty\n")
    .replace("line 300\n", "line 300.5\n");
  for (const name of ["a.ts", "b.ts"]) await put(made, name, text);
  await put(made, "c.ts", "all of it is new\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "a.ts").click();
  const viewed = drawerOf(page).getByText(/^\d of 3 viewed$/);
  const head = page.locator(".view-acts");
  const button = (name: string) => head.getByRole("button", { name });
  const rows = (name: string) => () => rowsIn(diffOf(page, name));

  // The words that make the difference, on both sides of it.
  const words = diffOf(page, "a.ts").locator("[data-changed]");
  await expect(words).toHaveText(["50", "fifty", ".5"]);

  // All of the file, and what was on screen is still there.
  const second = diffOf(page, "a.ts").getByText("line 300.5");
  await expect(second).toBeInViewport();
  await button("Whole file").click();
  await expect.poll(rows("a.ts")).toContain(" line 40");
  const first = diffOf(page, "a.ts").getByText("line fifty");
  await expect(first).toBeInViewport();
  await expect(second).toHaveCount(0);
  await button("Next change").click();
  await expect(second).toBeInViewport();
  await button("Previous change").click();
  await expect(first).toBeInViewport();
  await diffOf(page, "a.ts").focus();
  await desk.press("n");
  await expect(second).toBeInViewport();
  expect(await violations(page)).toEqual([]);
  await button("Only the changes").click();
  await expect.poll(rows("a.ts")).not.toContain(" line 290");
  await expect(second).toBeInViewport();

  // With the mouse and with the key, to the end.
  await button("Viewed, next file").click();
  await desk.shows(`${SESSION} [b.ts, File, preview]`);
  await expect(viewed).toHaveText("1 of 3 viewed");
  await expect(diffOf(page, "b.ts")).toBeFocused();
  await desk.press("v");
  await desk.shows(`${SESSION} [c.ts, File, preview]`);
  await expect(diffOf(page, "c.ts")).toBeFocused();
  await expect(button("Whole file")).toHaveCount(0);
  await expect(button("Mark as viewed")).toBeVisible();
  await desk.press("v");
  await expect(head).toContainText("All files are viewed");
  await expect(viewed).toHaveText("3 of 3 viewed");
  await desk.shows(`${SESSION} [c.ts, File, preview]`);
  expect(await violations(page)).toEqual([]);

  // It can be taken back, and a file that changes again is one to view.
  await button("Viewed").click();
  await expect(viewed).toHaveText("2 of 3 viewed");
  await desk.press("v");
  await expect(viewed).toHaveText("3 of 3 viewed");
  await put(made, "a.ts", text.replace("line 60\n", "line sixty\n"));
  await expect(viewed).toHaveText("2 of 3 viewed");
  await expect(button("Viewed")).toBeVisible();
  await expect(head).not.toContainText("All files are viewed");
});

test("file_tab_diff: the lines that git has, also of a file with a new name", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, "src/cart.ts", numbered(80));
    await put(main, "src/old-name.ts", numbered(40, "word"));
    await put(main, "gone.txt", "one\ntwo");
    await git(main, "add", "src", "gone.txt");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  const text = numbered(80)
    .replace("line 7\n", "")
    .replace("line 50\n", "\tline\u202e 50\n<b>more</b>\n");
  await put(made, "src/cart.ts", text);
  await git(made, "mv", "src/old-name.ts", "src/new-name.ts");
  await put(
    made,
    "src/new-name.ts",
    numbered(40, "word").replace("word 9\n", "WORD\n"),
  );
  await rm(join(made, "gone.txt"));
  await toSize(ws, 1440, 900);
  await toggle(desk);

  const byGit = async (...paths: string[]) => {
    const said = await git(made, "diff", "-M", "HEAD", "--", ...paths);
    const all = said.split("\n");
    return all
      .slice(all.findIndex((line) => line.startsWith("@@")))
      .filter((line) => !line.startsWith("\\"))
      .map((line) => (line.startsWith("@@") ? "@" : line))
      .map((line) => line.replace("\u202e", "<U+202E>"));
  };
  await changeOf(page, "cart.ts").click();
  await expect
    .poll(() => rowsIn(diffOf(page, "cart.ts")))
    .toEqual(await byGit("src/cart.ts"));
  await expect(page.locator(".view")).toContainText("+2");
  await expect(page.locator(".view")).toContainText(
    "Compared with the branch's start",
  );
  // It follows the choice of the drawer.
  await drawerOf(page).getByLabel("Compared with").selectOption("uncommitted");
  await expect(page.locator(".view")).toContainText(
    "Compared with the last commit",
  );

  await changeOf(page, "new-name.ts").click();
  await expect
    .poll(() => rowsIn(diffOf(page, "new-name.ts")))
    .toEqual(await byGit("src/old-name.ts", "src/new-name.ts"));
  await expect(page.locator(".view-before")).toHaveText(
    /^Renamed from src\/old-name\.ts/,
  );
  await expect(changeOf(page, "new-name.ts")).toHaveAccessibleName(
    /, Renamed from src\/old-name\.ts, /,
  );
  await changeOf(page, "gone.txt").click();
  const gone = diffOf(page, "gone.txt");
  await expect.poll(() => rowsIn(gone)).toEqual(["@", "-one", "-two"]);
  await expect(gone).toContainText("no line break at the end");

  // Whoever takes a change back sees that there is none.
  await changeOf(page, "cart.ts").dblclick();
  await expect(diffOf(page, "cart.ts")).toBeVisible();
  await git(made, "checkout", "-q", "src/cart.ts");
  await expect(diffOf(page, "cart.ts")).toContainText("No line is different");
});

test("file_tab_states: a sentence in place of what can't be shown", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  const name = "new\u202etxt.md";
  await put(made, "empty.txt", "");
  await writeFile(join(made, "picture.png"), Buffer.from([137, 80, 0, 1, 0]));
  await writeFile(
    join(made, "latin.txt"),
    Buffer.from("caf\u00e9\n", "latin1"),
  );
  await put(made, "large.txt", "x".repeat(2 * 1024 * 1024 + 1));
  await put(made, "many.txt", "\n".repeat(50_001));
  await put(made, name, "one\rtwo \u202ethree\n");
  await symlink("empty.txt", join(made, "link"));
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  for (const [name, words] of [
    ["empty.txt", "This file is empty"],
    ["picture.png", "This isn't text"],
    ["latin.txt", "Goober can't read this text"],
    ["large.txt", "This is too large to show here"],
  ] as const) {
    await fileOf(page, name).click();
    await expect(textOf(page, name)).toContainText(words);
    expect(await violations(page)).toEqual([]);
  }
  await fileOf(page, "many.txt").click();
  await expect(page.locator(".view")).toContainText(
    "Only the first 50,000 of 50,001 lines are shown.",
  );

  // Characters that hide are written out in its name and in what is in it.
  const written = "new<U+202E>txt.md";
  await fileOf(page, written).click();
  await desk.shows(`${SESSION} [${written}, File, preview]`);
  await expect
    .poll(() => rowsIn(textOf(page, written)))
    .toEqual(["one<U+000D>two <U+202E>three"]);
  expect(await page.content()).not.toContain("\u202e");

  // A link leads nowhere, and what was there stays.
  await fileOf(page, "link").click();
  await expect(desk.toast).toContainText("This is a link");
  await desk.shows(`${SESSION} [${written}, File, preview]`);

  // It goes and comes back while it is open.
  await fileOf(page, "empty.txt").click();
  const panel = textOf(page, "empty.txt");
  await expect(panel).toContainText("This file is empty");
  await rm(join(made, "empty.txt"));
  await expect(panel).toContainText("This file isn't there any more");
  await put(made, "empty.txt", "again\n");
  await expect.poll(() => rowsIn(panel)).toEqual(["again"]);
  await expect(panel).not.toContainText("any more");
});

test("file_tab_secrets: nothing of such a file is shown until the user wants it", async ({
  ws,
}) => {
  const canary = "canary-91bd03";
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, ".env.local", "A=1\n");
    await git(main, "add", "-f", ".env.local");
    await git(main, "commit", "-q", "-m", "Second");
  });
  await put(made, ".env.local", `KEY=${canary}\n`);
  const asks = "This file may contain secrets";
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, ".env.local").dblclick();
  const diff = diffOf(page, ".env.local");
  await expect(diff).toContainText(asks);
  expect(await page.content()).not.toContain(canary);
  expect(await violations(page)).toEqual([]);
  // Also when it changes, and by its other view.
  await put(made, ".env.local", `KEY=${canary}\nMORE=${canary}\n`);
  await expect(changeOf(page, ".env.local")).toHaveAccessibleName(/2 added/);
  await expect(diff).toContainText(asks);
  await partOf(page, "Files").click();
  await fileOf(page, ".env.local").click();
  const text = textOf(page, ".env.local");
  await expect(text).toContainText(asks);
  expect(await page.content()).not.toContain(canary);

  await text.getByRole("button", { name: "Show file" }).click();
  await expect
    .poll(() => rowsIn(text))
    .toEqual([`KEY=${canary}`, `MORE=${canary}`]);
  await expect(text).toBeFocused();
  // Nothing of it is anywhere else: no tooltip, no name.
  const elsewhere = await page.evaluate(() => {
    const copy = document.body.cloneNode(true) as HTMLElement;
    for (const it of copy.querySelectorAll(".view-text")) it.remove();
    return copy.outerHTML;
  });
  expect(elsewhere).not.toContain(canary);
  expect(JSON.stringify(await desk.stored())).not.toContain(canary);

  // Goober doesn't remember it, and nothing of it was written down.
  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(textOf(desk.page, ".env.local")).toContainText(asks);
  expect(await desk.page.content()).not.toContain(canary);
  await ws.goober.close();
  await ws.goober.stopEngine();
  const found = await filesWith(ws.goober.dir, canary);
  expect(found.filter((path) => !path.endsWith("/.env.local"))).toEqual([]);
});

test("file_tab_follows: a file that is written to is never a mix of two", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  const version = (at: number) => numbered(300, `v${at} line`);
  await put(made, "log.txt", version(0));
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  await fileOf(page, "log.txt").dblclick();
  const panel = textOf(page, "log.txt");
  await expect.poll(async () => (await rowsIn(panel))[0]).toBe("v0 line 1");
  await panel.evaluate((it) => it.scrollTo(0, 2_000));
  await expect.poll(async () => (await rowsIn(panel))[0]).not.toBe("v0 line 1");
  const [before] = await rowsIn(panel);

  await panel.evaluate((it) => {
    const seen: string[] = [];
    Object.assign(window, { seen });
    new MutationObserver(() => {
      const lines = [...it.querySelectorAll(".view-text")];
      const all = lines.map((line) => line.textContent?.split(" ")[0]);
      const now = [...new Set(all)].join(" and ");
      if (seen.at(-1) !== now) seen.push(now);
    }).observe(it, { subtree: true, childList: true, characterData: true });
  });
  for (let at = 1; at <= 5; at++) {
    await put(made, "log.txt", version(at));
    await expect
      .poll(async () => (await rowsIn(panel))[0])
      // The same place of the file is in sight.
      .toBe(before?.replace("v0", `v${at}`));
  }
  const seen = await page.evaluate(
    () => (window as unknown as { seen: string[] }).seen,
  );
  expect(seen.at(-1)).toBe("v5");
  // Whoever writes a file empties it first, and that can be what is found.
  for (const one of seen) expect(one).toMatch(/^(v\d)?$/);

  // It has fewer lines now, and what is left of them is in sight.
  await put(made, "log.txt", "short\n");
  await expect.poll(() => rowsIn(panel)).toEqual(["short"]);
});

test("file_tab_long_lines: a file of one line is cut, and so is the page", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  const [first, all] = ["<U+200B>", 1_900_000];
  await put(
    made,
    "bundle.min.js",
    `\u200b${"var a=1;".repeat(all / 8)}\nlast\n`,
  );
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const cut = async (panel: Locator, sign: string) => {
    await expect
      .poll(async () => (await rowsIn(panel)).filter((row) => row !== "@"))
      .toEqual([
        `${sign}${first}${"var a=1;".repeat(125).slice(0, 999)}`,
        `${sign}last`,
      ]);
    await expect(panel).toContainText(
      `… ${(all - 999).toLocaleString("en")} more characters`,
    );
    const size = await page.evaluate(() => document.body.innerHTML.length);
    expect(size).toBeLessThan(200_000);
  };
  await changeOf(page, "bundle.min.js").click();
  const diff = diffOf(page, "bundle.min.js");
  await expect(diff).toContainText("A lot has changed in this file");
  await diff.getByRole("button", { name: "Show it anyway" }).click();
  await cut(diff, "+");
  await expect(diff).toBeFocused();
  await partOf(page, "Files").click();
  await fileOf(page, "bundle.min.js").click();
  await cut(textOf(page, "bundle.min.js"), "");
});

test("watch_visible_only: the tab of a file follows it without the drawer", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  const { channel_id } = await ws.call("project.get", { id: desk.project });
  const spare: string[] = [];
  for (const name of ["One", "Two"]) {
    const path = await ws.folder(name);
    const workspace = { kind: "folder", path } as const;
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id,
      name,
      workspace,
    });
    spare.push(id);
  }
  const watched = () => watchedByApp(ws, spare as [string, string]);
  await put(made, "note.txt", "one\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "note.txt").dblclick();
  await expect
    .poll(() => rowsIn(diffOf(page, "note.txt")))
    .toEqual(["@", "+one"]);
  // Both look at the same folder.
  await expect.poll(watched).toBe(1);
  await buttonOf(page).click();
  await expect(drawerOf(page)).toHaveCount(0);
  await expect.poll(watched).toBe(1);
  await put(made, "note.txt", "one\ntwo\n");
  await expect
    .poll(() => rowsIn(diffOf(page, "note.txt")))
    .toEqual(["@", "+one", "+two"]);
  // Behind another tab nobody looks at it.
  await desk.tab("Payment step").click();
  await expect.poll(watched).toBe(0);
});

test("editor_opens: a file alone, and the whole folder once the user knows what it can do", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "fees.ts", "export const fee = 1;\n");
  // An engine for tests looks for apps in its own folder, and starts nothing else.
  const apps = join(ws.goober.dir, "applications");
  for (const app of ["Zed.app", "Nova.app"]) {
    await mkdir(join(apps, app, "Contents"), { recursive: true });
    await writeFile(join(apps, app, "Contents", "Info.plist"), "");
  }
  const told = join(apps, "told");
  const open = join(apps, "open");
  // In one step, or it could be read and removed before anything is in it.
  await writeFile(
    open,
    `#!/bin/sh\nprintf '%s|' "$@" > '${told}.new' && mv '${told}.new' '${told}'\n`,
  );
  await chmod(open, 0o755);
  const zed = join(apps, "Zed.app");
  const opened = async () => {
    const text = await readFile(told, "utf8").catch(() => "");
    // Only what was read. It can have come right after somebody looked for it.
    if (text !== "") await rm(told);
    return text;
  };

  await toSize(ws, 1440, 900);
  await toggle(desk);
  const inTab = page.locator(".view").getByRole("button", { name: /^Open in/ });
  await changeOf(page, "fees.ts").click();
  await inTab.click();
  const file = join(made, "fees.ts");
  await expect.poll(opened).toBe(`-a|${zed}|${file}|`);
  const whole = drawerOf(page).getByRole("button", {
    name: "Open the folder in Zed",
  });
  const question = page.getByRole("dialog", {
    name: "Open the whole folder in Zed?",
  });
  await whole.click();
  await expect(question).toContainText("Zed can run what is set up in there");
  expect(await violations(page)).toEqual([]);
  // Return, pressed out of habit, opens nothing.
  await page.keyboard.press("Enter");
  await expect(question).toHaveCount(0);
  await whole.click();
  expect(await opened()).toBe("");
  await question.getByRole("button", { name: "Open the folder" }).click();
  await expect.poll(opened).toBe(`-a|${zed}|${made}|`);
  await expect(question).toHaveCount(0);
  // It asks only once.
  await whole.click();
  await expect.poll(opened).toBe(`-a|${zed}|${made}|`);

  await ws.call("settings.set", { key: "tools.editor", value: "nova" });
  await expect(inTab).toHaveAccessibleName("Open in Nova");
  await changeOf(page, "fees.ts").click();
  await page.keyboard.press("e");
  await expect.poll(opened).toContain(join(apps, "Nova.app"));

  // It says so when it didn't work.
  await writeFile(open, "#!/bin/sh\nexit 1\n");
  await inTab.click();
  await expect(page.locator(".toast")).toContainText("macOS didn't open Nova.");
});

test("printed_path_opens: a file that a program names, at its line, and nothing else", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "src/pay.ts", numbered(400));
  await put(made, "secret.txt", "in the project\n");
  const outside = join(ws.goober.dir, "home/outside.txt");
  await writeFile(outside, "not in the project\n");
  await toSize(ws, 1440, 900);
  await desk.script(
    "said.txt",
    [
      "Update(src/pay.ts:250)",
      `at ${made}/src/pay.ts:7:3`,
      outside,
      "src/none.ts:3",
      "",
    ].join("\n"),
  );
  await desk.terminalBy("Meta+t");
  await desk.type("clear; cat ~/said.txt");
  await desk.reads(/none\.ts:3/);
  const pane = page.locator(".terminal-pane:visible");
  /** At a character of a row, both counted from 0. */
  const click = async (row: number, column: number, keys: "Meta"[]) => {
    const box = await pane.locator(".xterm-screen").boundingBox();
    // The field that is typed into is as large as the cell that it is over.
    const [width, height] = await pane
      .locator(".xterm-helper-textarea")
      .evaluate(({ style }) => [style.width, style.height].map(parseFloat));
    if (!box || !width || !height) throw new Error("there is no screen");
    const x = box.x + (column + 0.5) * width;
    const y = box.y + (row + 0.5) * height;
    // The emulator looks for links where the pointer comes from somewhere else.
    await page.mouse.move(box.x + box.width - 20, box.y + box.height - 20);
    await page.mouse.move(x - 2, y);
    await page.mouse.move(x, y);
    const isLink = page.locator(
      ".terminal-pane:visible .xterm[title*=Command]",
    );
    const found = await isLink.waitFor({ timeout: 2_000 }).then(
      () => true,
      () => false,
    );
    for (const key of keys) await page.keyboard.down(key);
    await page.mouse.click(x, y);
    for (const key of keys) await page.keyboard.up(key);
    return found;
  };
  const names = () => desk.tabs.allTextContents();

  // Only text for a click without the key, and for what isn't in the project.
  expect(await click(0, 12, [])).toBe(true);
  expect(await click(2, 4, ["Meta"])).toBe(false);
  expect(await click(3, 4, ["Meta"])).toBe(false);
  expect(await names()).toHaveLength(2);

  await click(0, 12, ["Meta"]);
  const text = textOf(page, "pay.ts");
  const marked = text.locator("[data-wanted]");
  await expect(marked).toHaveText(/line 250$/);
  await expect(marked).toBeInViewport();
  await expect(text).toBeFocused();
  expect(await violations(page)).toEqual([]);

  // The same file again, at another line and by its whole path.
  await desk.tab("Terminal 1").click();
  await click(1, 40, ["Meta"]);
  await expect(marked).toHaveText(/line 7$/);
  await expect(marked).toBeInViewport();
  expect(await names()).toHaveLength(3);

  // By the search too.
  await page.keyboard.press("Meta+k");
  await page.getByRole("combobox").fill("pay.ts:300");
  // Not the row that begins a session with these words, which is there before.
  await expect(page.locator('[role=option][data-kind="file"]')).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(marked).toHaveText(/line 300$/);
});
