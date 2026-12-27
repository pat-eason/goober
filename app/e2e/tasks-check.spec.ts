// The check of the open tasks, before a coding tool is asked for them: every word
// of them is on the screen once before they count as confirmed.

import { Handoff } from "./handoff.ts";
import { addTask } from "./plan.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** Each is higher than what a small window has room for beside another one. */
const TASKS = [
  "Add a refund button",
  "Send the refund",
  "Show refunds that failed",
].map((title) => ({
  title,
  details: Array.from(
    { length: 8 },
    (_, at) => `Line ${at + 1} of what to do for it.`,
  ).join("\n"),
  done_when: `The last word on "${title}".`,
}));

async function planned(ws: Workspace): Promise<Handoff> {
  const it = await Handoff.open(ws);
  for (const each of TASKS) await addTask(ws, it.project, it.session, each);
  return it;
}

const lastWords = (it: Handoff, title: string) =>
  it.at.getByText(`The last word on "${title}".`);

test("check_whole: nothing can be confirmed before the end of it was on the screen", async ({
  ws,
}) => {
  await toSize(ws, 860, 600);
  const it = await planned(ws);
  const { page } = ws;
  await it.fromTop.click();
  await it.is("open_tasks");
  await expect(it.news).toContainText("3 tasks are open.");
  await expect(lastWords(it, "Show refunds that failed")).not.toBeInViewport();
  const confirm = it.bar.getByRole("button", { name: "Confirm 3 tasks" });

  // Nobody has moved the page. There is no such button for the mouse, and no key
  // that does it.
  await expect(it.readOn).toBeVisible();
  await expect(confirm).toHaveCount(0);
  await expect(it.start).toHaveCount(0);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Meta+Enter");
  await it.bar.getByRole("button").evaluateAll((all) =>
    // From the last to the first, so that none of them has the keyboard in the end.
    all.reverse().map((each) => (each as HTMLElement).focus()),
  );
  await expect(confirm).toHaveCount(0);
  await it.is("open_tasks");
  expect(await violations(page)).toEqual([]);

  // Reading leads to it. It comes with the end of the last one.
  for (let clicks = 0; await it.readOn.isVisible(); clicks++) {
    expect(clicks).toBeLessThan(12);
    await expect(confirm).toHaveCount(0);
    await it.readOn.click();
    await page.evaluate(async () => {
      for (let frames = 0; frames < 5; frames++)
        await new Promise(requestAnimationFrame);
    });
  }
  await expect(lastWords(it, "Show refunds that failed")).toBeInViewport();
  await expect(confirm).toHaveAttribute("data-ready");
  await confirm.click();

  // What was confirmed is not to be read a second time. The rest of it is.
  await it.is("ready");
  const text = await it.text();
  for (const { title } of TASKS) expect(text).toContain(title);
  expect(await it.runs()).toEqual([]);
});
