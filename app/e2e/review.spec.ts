// Comments on the lines of a file: to write them as fast as on paper, to find all
// of them again, and what becomes of them when the file changes. With real folders
// and repositories in the real engine.

import type { Locator } from "@playwright/test";
import {
  changeOf,
  drawerOf,
  fileOf,
  onBranch,
  partOf,
  put,
  toggle,
} from "./drawer.ts";
import {
  bodiesIn,
  CART_NEW,
  cardWith,
  changeOfTwo,
  commentsIn,
  fieldIn,
  folderOf,
  Hands,
  lineWith,
  listed,
  listIn,
  numberOf,
  panelOf,
} from "./reviews.ts";
import {
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
} from "./workspace.ts";

/** How far down in the window something begins. */
const topOf = async (what: Locator): Promise<number> =>
  Math.round((await what.boundingBox())?.y ?? Number.NaN);

test("review_flow: with the mouse, two comments take two clicks", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "cart.ts").click();
  const cart = panelOf(page, "cart.ts");
  await expect(lineWith(cart, "item.count")).toBeVisible();

  // Straight from the line to the first letter. The next line keeps the first one.
  const hands = new Hands(page);
  await hands.click(numberOf(cart, "item.count"));
  await hands.write("What if there is no count?");
  await hands.click(numberOf(cart, "return sum"));
  await hands.write("Round this.\nIt is money.");
  expect([hands.clicks, hands.keys]).toEqual([2, 0]);
  await expect(cardWith(page, "What if there is no count?")).toContainText(
    /^Line 4\s*Not sent yet/,
  );
  await expect(fieldIn(page)).toHaveValue("Round this.\nIt is money.");

  // Nobody has said that it is finished, and the engine has it all the same.
  const both = ["What if there is no count?", "Round this.\nIt is money."];
  await expect.poll(() => bodiesIn(ws, folder)).toEqual(both);
  expect(await commentsIn(ws, folder)).toMatchObject([
    {
      place: { path: "src/cart.ts", side: "new", start_line: 4, end_line: 4 },
      quote: "    sum += item.price * item.count;",
      state: "draft",
      lines: "current",
    },
    { place: { start_line: 7, end_line: 7 }, quote: "  return sum;" },
  ]);
  await expect
    .poll(() => listed(page))
    .toEqual([
      "Comments to send 2",
      "cart.ts Line 4 | What if there is no count?",
      "cart.ts Line 7 | Round this. It is money.",
    ]);

  // Several lines, with one drag over their numbers.
  const [from, to] = [
    await numberOf(cart, "let sum").boundingBox(),
    await numberOf(cart, "item.count").boundingBox(),
  ];
  if (!from || !to) throw new Error("the lines are not there");
  await page.mouse.move(from.x + 4, from.y + 4);
  await page.mouse.down();
  await page.mouse.move(to.x + 4, to.y + 4, { steps: 5 });
  await page.mouse.up();
  await expect(
    page.getByRole("textbox", { name: "Comment on lines 2 to 4" }),
  ).toBeFocused();
  // Nothing was written, so there is no comment.
  await desk.press("Escape");
  await expect(fieldIn(page)).toHaveCount(0);
  await expect(cart).toBeFocused();
  expect(await bodiesIn(ws, folder)).toEqual(both);

  // A line that is gone is on the other side.
  await numberOf(cart, "sum += item.price;").click();
  await page.keyboard.type("Good that this is gone.");
  await expect(
    page.getByRole("textbox", { name: "Comment on removed line 4" }),
  ).toBeFocused();
  await desk.press("Meta+Enter");
  await expect(cart).toBeFocused();
  await expect
    .poll(async () => (await commentsIn(ws, folder))[0])
    .toMatchObject({
      place: { side: "old", start_line: 4, compare: "since_base" },
      quote: "    sum += item.price;",
      lines: "current",
    });
});

test("review_flow: with the keys alone, from file to file and to all of them", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await page.getByRole("listbox", { name: "Changed files" }).focus();
  // The first one opens it, and the second one goes there.
  await desk.press("Enter");
  await desk.shows("Payment step, Session [card.ts, File, preview]");
  await desk.press("Enter");
  const card = panelOf(page, "card.ts");
  await expect(card).toBeFocused();
  const hands = new Hands(page);
  // The first change is what somebody looks at first.
  await hands.press("n");
  await hands.press("c");
  await expect(fieldIn(page)).toBeFocused();
  await hands.write("Not three times.");
  await hands.press("Meta+Enter");
  await expect(card).toBeFocused();
  await hands.press("v");
  const cart = panelOf(page, "cart.ts");
  await expect(cart).toBeFocused();
  // The file may not be there yet, and all of it counts.
  await hands.press("n");
  await hands.press("c");
  await hands.write("What if there is no count?");
  await expect(fieldIn(page)).toBeFocused();
  await expect(fieldIn(page)).toHaveValue("What if there is no count?");
  await hands.press("Meta+Enter");
  await expect(cart).toBeFocused();
  expect(hands.clicks).toBe(0);
  // Three for each comment, and one for the next file.
  expect(hands.keys).toBe(7);
  await expect
    .poll(() => bodiesIn(ws, folder))
    .toEqual(["Not three times.", "What if there is no count?"]);
  // What the change has made of the line, and not what it was before.
  const places = (await commentsIn(ws, folder)).map(({ place }) => place);
  expect(places).toMatchObject([
    { path: "src/card.ts", side: "new", start_line: 2, end_line: 2 },
    { path: "src/cart.ts", side: "new", start_line: 4, end_line: 4 },
  ]);

  // From the list to a comment in another file.
  const list = listIn(page).getByRole("listbox");
  await list.focus();
  await desk.press("Home", "Enter");
  await expect(card).toBeFocused();
  await expect(cardWith(page, "Not three times.")).toBeInViewport();
  // It goes on with what is there, and does not begin another one.
  await desk.press("c");
  await expect(fieldIn(page)).toHaveValue("Not three times.");
  await page.keyboard.type(" Once.");
  await desk.press("Meta+Enter");
  await expect
    .poll(() => bodiesIn(ws, folder))
    .toEqual(["Not three times. Once.", "What if there is no count?"]);

  // More lines than one, over the one that was removed between them.
  await list.focus();
  await desk.press("End", "Enter");
  await expect(cart).toBeFocused();
  await expect(cardWith(page, "What if there is no count?")).toBeInViewport();
  await desk.press("ArrowUp", "ArrowUp");
  await desk.press("Shift+ArrowDown", "Shift+ArrowDown", "c");
  await expect(fieldIn(page)).toHaveAccessibleName("Comment on lines 3 to 5");
  await desk.press("Escape");
});

test("review_not_lost: another tab, a new page, a crash, and no engine", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(desk.page, "cart.ts").click();
  const write = async (text: string) => {
    await numberOf(panelOf(desk.page, "cart.ts"), "item.count").click();
    await expect(fieldIn(desk.page)).toBeFocused();
    await desk.page.keyboard.press("Meta+ArrowDown");
    await desk.page.keyboard.type(text);
  };
  await write("One");
  // Somebody looks at something else in the middle of a word.
  await desk.tab("Payment step").click();
  await expect(fieldIn(desk.page)).toHaveCount(0);
  await desk.tab("cart.ts").click();
  await expect(fieldIn(desk.page)).toHaveValue("One");
  await expect.poll(() => bodiesIn(ws, folder)).toEqual(["One"]);

  await write(", two");
  await expect.poll(() => bodiesIn(ws, folder)).toEqual(["One, two"]);
  await desk.page.reload();
  await expect(cardWith(desk.page, "One, two")).toBeVisible();

  // The engine is away while somebody writes. The app starts another one.
  await write(", three");
  await ws.goober.stopEngine("SIGKILL");
  await desk.page.keyboard.type(", four");
  await desk.press("Meta+Enter");
  await expect
    .poll(() => bodiesIn(ws, folder).catch(() => []), { timeout: 60_000 })
    .toEqual(["One, two, three, four"]);

  await ws.restart();
  await toSize(ws, 1440, 900);
  await desk.show();
  await expect(cardWith(desk.page, "One, two, three, four")).toBeVisible();
  await expect
    .poll(() => listed(desk.page))
    .toEqual(["Comments to send 1", "cart.ts Line 4 | One, two, three, four"]);
});

test("review_two_windows: what another window has written stays", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "cart.ts").click();
  await numberOf(panelOf(page, "cart.ts"), "item.count").click();
  await page.keyboard.type("Mine");
  await expect.poll(() => bodiesIn(ws, folder)).toEqual(["Mine"]);
  const [comment] = await commentsIn(ws, folder);
  if (!comment) throw new Error("it is not there");
  await ws.call("review.update", {
    id: comment.id,
    body: "Theirs",
    revision: comment.revision,
  });
  await page.keyboard.type(", and more");
  await expect(desk.toast).toContainText(
    "What you wrote here is now a comment of its own.",
  );
  await expect(fieldIn(page)).toHaveValue("Mine, and more");
  await expect
    .poll(async () => (await bodiesIn(ws, folder)).sort())
    .toEqual(["Mine, and more", "Theirs"]);
  await expect(cardWith(page, "Theirs")).toBeVisible();

  // To delete one has a way back.
  await desk.press("Meta+Enter");
  await cardWith(page, "Theirs")
    .getByRole("button", { name: "Delete" })
    .click();
  await expect.poll(() => bodiesIn(ws, folder)).toEqual(["Mine, and more"]);
  await desk.toast.getByRole("button", { name: "Undo" }).click();
  await expect
    .poll(async () => (await bodiesIn(ws, folder)).sort())
    .toEqual(["Mine, and more", "Theirs"]);
});

test("review_changed_label: it stays where it is, and says what the line said", async ({
  ws,
}) => {
  // Long enough for the text to be moved.
  const more = Array.from({ length: 80 }, (_, at) => `// ${at}\n`).join("");
  const { desk, made, folder } = await changeOfTwo(ws, more);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await changeOf(page, "cart.ts").click();
  const cart = panelOf(page, "cart.ts");
  await numberOf(cart, "item.count").click();
  await page.keyboard.type("What if there is no count?");
  await desk.press("Meta+Enter");
  await expect.poll(() => bodiesIn(ws, folder)).toHaveLength(1);
  const comment = cardWith(page, "What if there is no count?");
  await expect(comment).not.toContainText("changed");

  // While somebody writes below another line, the file changes above it.
  await numberOf(cart, "return sum").click();
  await page.keyboard.type("Round");
  const was = await topOf(fieldIn(page));
  await put(
    made,
    "src/cart.ts",
    CART_NEW.replace("item.count", "(item.count ?? 1)").replace(
      "    log(item);\n",
      "    log(item);\n    count(item);\n    more(item);\n",
    ) + more,
  );
  await expect(comment).toContainText("The line has changed");
  await expect(comment).toContainText("The line said:");
  await expect(comment.locator("pre")).toHaveText(
    "    sum += item.price * item.count;",
  );
  await expect(fieldIn(page)).toBeFocused();
  await page.keyboard.type(" this.");
  await expect(fieldIn(page)).toHaveValue("Round this.");
  expect(await topOf(fieldIn(page))).toBe(was);
  await desk.press("Meta+Enter");
  // It is about line 7, whatever is there now.
  await expect
    .poll(async () => (await commentsIn(ws, folder)).map((it) => it.place))
    .toMatchObject([{ start_line: 4 }, { start_line: 7 }]);
  await expect
    .poll(() => listed(page))
    .toEqual([
      "Comments to send 2",
      "cart.ts Line 4 | What if there is no count? | The line has changed",
      "cart.ts Line 7 | Round this. | The line has changed",
    ]);
  expect(await violations(page)).toEqual([]);

  // The line says the same again, and then there is no file any more.
  await put(made, "src/cart.ts", CART_NEW + more);
  await expect(comment).not.toContainText("changed");
  await git(made, "rm", "-q", "-f", "src/cart.ts");
  await expect
    .poll(async () => (await listed(page))[1])
    .toContain("The file is gone");
});

test("review_secrets: what such a line says is kept nowhere", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const folder = await folderOf(ws, desk);
  const { page } = desk;
  await toSize(ws, 1440, 900);
  // By its name, whatever is in it.
  await put(made, "id_ed25519", "KEY=not-a-real-key\n");
  await toggle(desk);
  await partOf(page, "Files").click();
  await fileOf(page, "id_ed25519").click();
  await page.getByRole("button", { name: "Show file" }).click();
  const text = panelOf(page, "id_ed25519", "Text of");
  await numberOf(text, "KEY=").click();
  await page.keyboard.type("Why is this here?");
  const says =
    "This file may contain secrets, so what the line says is left out.";
  await expect(page.getByText(says)).toBeVisible();
  await desk.press("Meta+Enter");
  await expect(cardWith(page, "Why is this here?")).toContainText(says);
  await expect
    .poll(async () => (await commentsIn(ws, folder)).map((it) => it.quote))
    .toEqual([null]);
});

test("review_scroll: 40 comments in 50,000 lines, and nothing moves by itself", async ({
  ws,
}) => {
  test.setTimeout(240_000);
  const count = 50_000;
  const { desk, made } = await onBranch(ws);
  const folder = await folderOf(ws, desk);
  const { page } = desk;
  const text = Array.from({ length: count }, (_, at) => `line ${at + 1}\n`);
  await put(made, "long.txt", text.join(""));
  for (let at = 1; at <= 40; at++) {
    const line = at * 1_250;
    await ws.call("review.add", {
      workspace_id: folder,
      client_id: `c-${at}`,
      place: {
        path: "long.txt",
        side: "new",
        start_line: line,
        end_line: line,
      },
      quote: `line ${line}`,
      // Not one of them is as high as the next one.
      body: Array.from({ length: (at % 7) + 1 }, () => `About ${line}`).join(
        "\n",
      ),
    });
  }
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  await fileOf(page, "long.txt").click();
  const panel = panelOf(page, "long.txt", "Text of");
  await expect(lineWith(panel, "line 1")).toBeVisible();
  await expect(panel.getByRole("article")).toHaveCount(40);
  // Each was measured before the lines were there, when it stood in no place yet.
  const [placed, unplaced] = await panel
    .locator(".view-between")
    .first()
    .evaluate((it: HTMLElement) => {
      const placed = it.offsetHeight;
      it.style.position = "static";
      const unplaced = it.offsetHeight;
      it.style.position = "";
      return [placed, unplaced];
    });
  expect(unplaced).toBe(placed);
  const height = () => panel.evaluate((it) => it.scrollHeight);
  const whole = await height();

  // Where it says that it is, there it is, from the top to the end and back.
  const scrollTo = (part: number) =>
    panel.evaluate((it, part) => {
      it.scrollTop = part * (it.scrollHeight - it.clientHeight);
    }, part);
  const exact = (line: number) =>
    panel.locator(".view-line", { hasText: new RegExp(`line ${line}$`) });
  for (const part of [0.25, 0.5, 0.75, 1, 0.5, 0]) {
    await scrollTo(part);
    // The rows on the screen follow each other, with nothing between them but a
    // comment, and none lies above another one.
    await expect(async () => {
      const places = await panel.evaluate((it) => {
        const { top, bottom } = it.getBoundingClientRect();
        return [...it.querySelectorAll(".view-line, .view-between")]
          .map((row) => row.getBoundingClientRect())
          .filter((row) => row.bottom > top && row.top < bottom)
          .map((row) => [row.top, row.bottom] as const)
          .sort((a, b) => a[0] - b[0]);
      });
      expect(places.length).toBeGreaterThan(20);
      for (const [at, [top]] of places.entries())
        if (at > 0)
          expect(Math.abs(top - (places[at - 1]?.[1] ?? 0))).toBeLessThan(1);
    }).toPass();
    expect(await height()).toBe(whole);
  }
  await scrollTo(1);
  await expect(exact(count)).toBeInViewport();

  // To the wheel it is a text like any other: as far as it is turned, it goes.
  await scrollTo(0.5);
  const at = () => panel.evaluate((it) => it.scrollTop);
  const before = await at();
  await panel.hover();
  for (let turn = 0; turn < 20; turn++) await page.mouse.wheel(0, 400);
  await expect.poll(async () => (await at()) - before).toBe(8_000);

  // Somebody reads from here on. Another window writes above that: far away, and
  // about the very line before it.
  const line = await panel.evaluate((it) => {
    const { top } = it.getBoundingClientRect();
    const first = [...it.querySelectorAll(".view-line")].find(
      (row) => row.getBoundingClientRect().top >= top,
    );
    const text = first?.querySelector(".view-text")?.textContent;
    return Number(text?.replace("line ", ""));
  });
  const stands = () => topOf(exact(line));
  const was = await stands();
  for (const above of [3, 700, line - 1]) {
    await ws.call("review.add", {
      workspace_id: folder,
      client_id: `new-${above}`,
      place: {
        path: "long.txt",
        side: "new",
        start_line: above,
        end_line: above,
      },
      quote: `line ${above}`,
      body: "One\nmore\nabove",
    });
  }
  await expect(panel.getByRole("article")).toHaveCount(43);
  await expect.poll(stands).toBe(was);
  const [first] = await commentsIn(ws, folder);
  await ws.call("review.delete", { id: first?.id ?? "" });
  await expect(panel.getByRole("article")).toHaveCount(42);
  await expect.poll(stands).toBe(was);
});

test("review_list_long: what a group is called stays in sight, and nothing is below it", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  for (let at = 1; at <= 20; at++)
    await ws.call("review.add", {
      workspace_id: folder,
      client_id: `c${at}`,
      place: {
        path: "src/cart.ts",
        side: "new",
        start_line: 4,
        end_line: 4,
      },
      quote: "    sum += item.price * item.count;",
      body: `Number ${at}`,
    });
  await toSize(ws, 1440, 900);
  await toggle(desk);
  const rows = listIn(page).locator(".review-rows");
  await expect(rows.getByRole("option")).toHaveCount(20);
  await rows.getByRole("listbox").focus();
  await desk.press("End");
  await expect.poll(() => rows.evaluate((it) => it.scrollTop)).not.toBe(0);
  // How far the chosen one is below the name, and the name below the edge.
  const places = () =>
    rows.evaluate((it) => {
      const box = (what: string) =>
        it.querySelector(what)?.getBoundingClientRect() ?? new DOMRect();
      const name = box(".review-group");
      const row = box("[aria-selected=true]");
      return [name.top - it.getBoundingClientRect().top, row.top - name.bottom];
    });
  for (let at = 0; at < 19; at++) {
    await desk.press("ArrowUp");
    const [name, row] = await places();
    expect(Math.abs(name ?? 9)).toBeLessThan(1);
    expect(row).toBeGreaterThan(-1);
  }
});

test("review_a11y: all of it can be read and used without a mouse", async ({
  ws,
}) => {
  const { desk, folder } = await changeOfTwo(ws);
  const { page } = desk;
  for (const [width, height] of [
    [1440, 900],
    [1024, 700],
  ] as const) {
    await toSize(ws, width, height);
    // It closes by itself where there is little room.
    await expect(drawerOf(page)).toHaveCount(0);
    await toggle(desk);
    await changeOf(page, "cart.ts").click();
    const cart = panelOf(page, "cart.ts");
    await numberOf(cart, "item.count").click();
    await page.keyboard.type("What if there is no count?");
    await expect(fieldIn(page)).toHaveAccessibleName("Comment on line 4");
    expect(await violations(page)).toEqual([]);
    await desk.press("Meta+Enter");
    await expect(cardWith(page, "What if there is")).toHaveAccessibleName(
      "Comment on line 4",
    );
    // Where there is little room, a file that is opened takes the drawer's place.
    if (width < 1200) {
      await expect(drawerOf(page)).toHaveCount(0);
      await toggle(desk);
    }
    await expect(listIn(page).getByRole("option")).toHaveCount(1);
    expect(await violations(page)).toEqual([]);
    await expectReachable(page);
    const [made] = await commentsIn(ws, folder);
    await ws.call("review.delete", { id: made?.id ?? "" });
    await expect(listIn(page)).toHaveCount(0);
  }
});
