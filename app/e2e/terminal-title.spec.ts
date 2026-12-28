// A coding tool says what it works on, and its tab is called that. With the
// stand-in for one, which prints the same signs as a real tool.

import { Desk, paneOf, tabOf } from "./desk.ts";
import { type Run, startRun, TOOL } from "./tools.ts";
import { expect, test, violations } from "./workspace.ts";

const titled = (run: Run, title: string) => run.print(`\u{1b}]0;${title}\u{7}`);

test("title_becomes_tab_name: until the user names it, and it says who has said it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page, tip } = desk;
  const [first, second] = [
    await startRun(ws, desk.project),
    await startRun(ws, desk.project),
  ];
  await desk.arrange(
    paneOf(
      tabOf("session", desk.session),
      tabOf("coding_run", first.id),
      tabOf("coding_run", second.id),
    ),
  );
  const names = () =>
    page
      .locator(".tab-name")
      .allTextContents()
      .then((all) => all.slice(1));
  await expect.poll(names).toEqual([TOOL, TOOL]);

  await titled(first, "\u2733 Round the fees\u{202e}");
  await titled(second, "\u2810 Refund limits");
  await expect.poll(names).toEqual(["Round the fees<U+202E>", "Refund limits"]);
  await expect(desk.tab(`Refund limits, ${TOOL}`)).toBeVisible();

  // Whose words these are.
  await desk.tab("Refund limits").hover();
  await page.mouse.move(400, 400);
  await desk.tab("Refund limits").hover();
  await expect(tip).toHaveText(`Refund limitsNamed by ${TOOL}.`);
  expect(await violations(page)).toEqual([]);
  await desk.press("Escape");

  // The name of the user comes first, and an empty one goes back.
  const rename = (name: string) =>
    ws.call("terminal.rename", { id: second.terminal, name });
  await rename("Mine");
  await expect.poll(names).toEqual(["Round the fees<U+202E>", "Mine"]);
  await titled(second, "Something else");
  await titled(first, "x".repeat(150));
  await expect.poll(names).toEqual([`${"x".repeat(59)}\u2026`, "Mine"]);
  await rename("");
  await expect
    .poll(names)
    .toEqual([`${"x".repeat(59)}\u2026`, "Something else"]);

  // What everything that runs says of them.
  await second.works();
  await ws.open("terminals");
  const rows = page
    .getByRole("navigation", { name: "Everything that runs" })
    .locator(".running-row");
  await expect(rows.last()).toHaveText(`Something else, At work, ${TOOL}`);

  // A page that is new asks for it, and has it at once.
  await page.reload();
  await expect(rows.last()).toHaveText(`Something else, At work, ${TOOL}`);

  // It is not in what is stored of the work area.
  const { layout } = await desk.stored();
  expect(JSON.stringify(layout)).not.toContain("Something else");
});
