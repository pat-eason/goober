// Finding a text in all files of a project, with a real repository in the real
// engine: what is found, how the keyboard gets there and back, and what is left out.

import type { Page } from "@playwright/test";
import { drawerOf, onBranch, put, saidOf, toggle, treeIn } from "./drawer.ts";
import { expect, test, toSize, violations } from "./workspace.ts";

const FIND = "Shift+Meta+KeyF";
const fieldOf = (page: Page) =>
  drawerOf(page).getByRole("textbox", { name: "Find in files" });
const linesOf = (page: Page) =>
  drawerOf(page)
    .getByRole("tree", { name: "Lines that were found" })
    .getByRole("treeitem");
/** The line that a file was opened at. */
const lineIn = (page: Page) => page.locator(".view-line[data-picked]");

const PAY = [
  "import { round } from './round.ts';",
  "",
  "export function total(sum: number) {",
  "  return sum + nextFee(sum);",
  "}",
  "const nextFee = (sum: number) => round(sum * 0.03);",
].join("\n");

test("find_in_files: from anywhere by its key, line by line, and back to the tree", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "src/pay.ts", PAY);
  await put(made, "docs/fees.md", "# Fees\n\nThe NEXTFEE is rounded up.\n");
  await put(made, ".env", "nextFee=secret\n");
  await put(made, "out.log", "nextFee\n");
  await put(made, ".gitignore", "*.log\n");
  await toSize(ws, 1440, 900);
  await expect(drawerOf(page)).toHaveCount(0);
  // The button is there once the app knows the folder.
  await toggle(desk);
  await toggle(desk);
  await expect(drawerOf(page)).toHaveCount(0);

  await desk.press(FIND);
  await expect(fieldOf(page)).toBeFocused();
  await page.keyboard.type("nextFee");
  await expect(linesOf(page)).toHaveCount(5);
  expect(await saidOf(linesOf(page))).toEqual([
    "fees.md, docs, 1 line",
    "  The NEXTFEE is rounded up., Line 3",
    "pay.ts, src, 2 lines",
    "  return sum + nextFee(sum);, Line 4",
    "  const nextFee = (sum: number) => round(sum * 0.03);, Line 6",
  ]);
  await expect(drawerOf(page)).toContainText("3 lines in 2 files");
  await expect(drawerOf(page)).toContainText(
    "1 file or folder wasn't searched. It may contain secrets",
  );
  expect(await violations(page)).toEqual([]);

  // The first line, and then the next ones while the keyboard stays in the list.
  await desk.press("Enter");
  await desk.press("Enter");
  await expect(desk.tab("fees.md")).toBeVisible();
  await expect(lineIn(page)).toContainText("The NEXTFEE is rounded up.");
  for (const key of ["ArrowDown", "ArrowDown", "ArrowDown", "Enter"])
    await desk.press(key);
  await expect(desk.tab("pay.ts")).toBeVisible();
  await expect(lineIn(page)).toContainText("const nextFee");
  await expect(desk.tab("fees.md")).toHaveCount(0);
  await expect(linesOf(page).last()).toHaveAttribute("aria-selected", "true");

  // A file's lines can be put away, and come back.
  await desk.press("ArrowLeft");
  await desk.press("ArrowLeft");
  await expect(linesOf(page)).toHaveCount(3);
  await desk.press("ArrowRight");
  await expect(linesOf(page)).toHaveCount(5);

  await desk.press(FIND);
  await expect(fieldOf(page)).toBeFocused();
  await page.keyboard.type("nothing like it");
  await expect(drawerOf(page)).toContainText("Nothing found for");
  await desk.press("Escape");
  await expect(fieldOf(page)).toHaveValue("");
  await expect.poll(() => treeIn(page)).toContain("src, New");
});

test("find_in_files: the search leads there, with what was typed", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "src/pay.ts", PAY);
  await toSize(ws, 1440, 900);
  const search = page.getByRole("dialog", { name: "Search" });
  const chosen = search.getByRole("option", { selected: true });
  await desk.press("Meta+KeyK");
  await page.keyboard.type("nextFee");
  await expect(chosen).toContainText('Find "nextFee" in files');
  await desk.press("Enter");
  await expect(search).toHaveCount(0);
  await expect(fieldOf(page)).toBeFocused();
  await expect(fieldOf(page)).toHaveValue("nextFee");
  await expect(linesOf(page)).toHaveCount(3);

  // From another page it is the session that was used last.
  await ws.open("home");
  await expect(drawerOf(page)).toHaveCount(0);
  await desk.press("Meta+KeyK");
  await page.keyboard.type("export function");
  await expect(chosen).toContainText('Find "export function" in files');
  await desk.press("Enter");
  await expect(fieldOf(page)).toBeFocused();
  await expect(linesOf(page)).toHaveCount(2);
});

test("find_in_files: it says when something has changed since, and moves nothing", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await put(made, "src/pay.ts", PAY);
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await desk.press(FIND);
  await page.keyboard.type("sum *");
  await expect(linesOf(page)).toHaveCount(2);
  await put(made, "src/more.ts", "const twice = sum * 2;\n");
  const again = drawerOf(page).getByRole("button", { name: "Search again" });
  await expect(again).toBeVisible();
  await expect(linesOf(page)).toHaveCount(2);
  await again.click();
  await expect(linesOf(page)).toHaveCount(4);
  await expect(again).toHaveCount(0);

  // What is selected in a file is looked for at once.
  await linesOf(page).filter({ hasText: "twice" }).click();
  await expect(lineIn(page)).toContainText("twice");
  await lineIn(page).getByText("const", { exact: true }).dblclick();
  await desk.press(FIND);
  await expect(fieldOf(page)).toHaveValue("const");
});
