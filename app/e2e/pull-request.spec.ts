// The pull request in the drawer, and its button in the top bar. What GitHub says is
// made up by each test: see pull-requests.ts, which lets no question about it through
// to an engine.

import {
  buttonOf,
  changed,
  drawerOf,
  edgeOf,
  partOf,
  put,
  seqOf,
  storedIn,
  toggle,
} from "./drawer.ts";
import {
  allPassed,
  changesRequested,
  check,
  checksOf,
  closed,
  conflicts,
  earlierCommit,
  expect,
  failedOnes,
  firstLine,
  link,
  merged,
  NOTICE,
  noChecks,
  noneYet,
  OFF,
  oldOne,
  type PullRequests,
  pane,
  prButton,
  problem,
  prTab,
  pullRequest,
  read,
  rowsIn,
  running,
  SECOND,
  someRun,
  test,
} from "./pull-requests.ts";
import { expectReachable, toSize, violations } from "./workspace.ts";

/** The page is hidden, or it is back. */
const show = ({ page }: PullRequests, state: "hidden" | "visible") =>
  page.evaluate((state) => {
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => state,
    });
    document.dispatchEvent(new Event("visibilitychange"));
  }, state);

const power = ({ between }: PullRequests, name: "suspend" | "resume") =>
  between.ws.goober.app.evaluate(
    ({ powerMonitor }, name) => void powerMonitor.emit(name),
    name,
  );

/** The next answers wait until the test lets them go. */
function hold(it: PullRequests): () => void {
  const gate = Promise.withResolvers<void>();
  it.between.later = (method) =>
    method === "pr.status" ? gate.promise : undefined;
  return () => {
    it.between.later = () => undefined;
    gate.resolve();
  };
}

// The first line, and the button -----------------------------------------------------

test("one_look_sentence: the first line, the button and what is heard say the same", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  const unreadable = () =>
    read("Checks are unreadable", {
      pull_request: pullRequest({ holds_unknown: true }),
      checks_problem: { code: "checks_unreadable", message: "Not clear." },
      freshness: { is_current: false },
    });
  it.status = allPassed;
  await it.open();
  for (const [status, line, word, heard, sure] of [
    [
      allPassed,
      "All 9 checks passed",
      "Passed",
      /^Pull request: Passed\. All 9 checks/,
      true,
    ],
    [
      failedOnes,
      "2 checks failed",
      "2 failed",
      /: 2 failed\. 2 checks failed\. Rev/,
      true,
    ],
    [
      someRun,
      "Running: 5 of 9 done",
      "5 of 9 done",
      /: Running: 5 of 9 done\. Updated/,
      true,
    ],
    [
      conflicts,
      "Has conflicts",
      "Has conflicts",
      /: Has conflicts\. All 9/,
      true,
    ],
    [
      changesRequested,
      "Changes requested",
      "Changes requested",
      /: Changes requested\. All 9/,
      true,
    ],
    [merged, "Merged", "Merged", /: Merged\. Updated/, true],
    [closed, "Closed", "Closed", /: Closed\. Updated/, true],
    [noChecks, "No checks reported", "No checks", /: No checks rep/, true],
    [noneYet, "No pull request yet", "No pull request", /: No pull re/, true],
    [unreadable, "Checks are unreadable", /^Unknown at /, /unreadable/, false],
  ] as const) {
    it.becomes(status);
    await expect(firstLine(page)).toHaveText(line);
    await expect(prButton(page)).toHaveText(word);
    await expect(prButton(page)).toHaveAccessibleName(heard);
    // All of it begins with that line for whoever listens.
    await expect(pane(page)).toHaveAccessibleName(new RegExp(`^${line}`));
    await expect(page.locator(".pr[data-sure]")).toHaveCount(sure ? 1 : 0);
  }
  // Below it is the rest, each with the mark that belongs to it.
  const others = pane(page).locator(".pr-holds > li");
  it.becomes(failedOnes);
  await expect(others).toHaveText(["Review required"]);
  it.becomes(conflicts);
  await expect(others).toHaveText(["All 9 checks passed"]);
  await expect(others.locator(".pr-mark")).toHaveAttribute(
    "data-mark",
    "passed",
  );
});

test("the button: it is only there where there is one to look for, and opens the drawer on it", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk } = it;
  await toSize(it.between.ws, 1440, 900);
  await desk.show();
  const files = page.getByRole("button", { name: "Files and changes" });
  await expect(files).toBeVisible();
  await expect.poll(() => it.asked()).toContain("pr.status");
  await expect(prButton(page)).toHaveCount(0);
  // Another window turns it on, and GitHub is not asked before.
  expect(it.asked()).not.toContain("pr.watch");
  it.becomes(failedOnes);
  await expect(prButton(page)).toHaveText("2 failed");

  await expect(prButton(page)).toHaveAttribute("aria-expanded", "false");
  await prButton(page).click();
  await expect(prTab(page)).toHaveAttribute("aria-selected", "true");
  await expect(prButton(page)).toHaveAttribute("aria-expanded", "true");
  await expect(pane(page)).toBeVisible();
  await expect
    .poll(async () => (await storedIn(desk))?.part)
    .toBe("pull_request");
  // On another part it leads to this one, and closes nothing.
  await partOf(page, "Files").click();
  await expect(prButton(page)).toHaveAttribute("aria-expanded", "false");
  await prButton(page).click();
  await expect(pane(page)).toBeVisible();
  await prButton(page).click();
  await expect(drawerOf(page)).toHaveCount(0);
  await expect(prButton(page)).toHaveText("2 failed");

  it.becomes(() => problem("no_remote", null));
  await expect(prButton(page)).toHaveCount(0);
});

test("the button in a narrow window: two marks, and all of it in a tooltip", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk } = it;
  it.status = failedOnes;
  await toSize(it.between.ws, 999, 700);
  await desk.show();
  await expect(prButton(page)).toBeVisible();
  await expect(prButton(page).locator(".pr-button-word")).toBeHidden();
  const all =
    "Pull request: 2 checks failed. Review required. Updated just now";
  await expect(prButton(page)).toHaveAccessibleName(
    all.replace("2 checks", "2 failed. 2 checks"),
  );
  await expect(desk.tip).toHaveCount(0);
  await prButton(page).hover();
  await expect(desk.tip).toHaveText(all);
  await page.mouse.move(400, 400);
  await expect(desk.tip).toHaveCount(0);
  // The keyboard brings it too.
  await page.getByRole("button", { name: "Files and changes" }).focus();
  await page.keyboard.press("Shift+Tab");
  await expect(prButton(page)).toBeFocused();
  await expect(desk.tip).toHaveText(all);
  await page.keyboard.press("Escape");
  await expect(desk.tip).toHaveCount(0);
});

// The checks -------------------------------------------------------------------------

test("checks: what failed is first, what went well is one line, and each says what it is", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  const long = "end-to-end tests of the checkout with gift cards (webkit, 14)";
  it.status = () =>
    read("2 checks failed", {
      checks: checksOf([
        check("pass", "lint"),
        check("pass", "types"),
        check("skipping", "release notes", { required: "no" }),
        check("fail", "unit tests", { required: "no", workflow: "Nightly" }),
        check("fail", long, { took: 754 * SECOND }),
        check("unknown", "new kind", { required: "unknown", took: null }),
        running("build", 200 * SECOND, { required: "no" }),
        running("build", 200 * SECOND, { workflow: "Release" }),
      ]),
    });
  await it.open();
  const heard = () =>
    rowsIn(page).evaluateAll((rows) =>
      rows.map((row) => row.querySelector(".unseen")?.textContent),
    );
  const out = "opens github.com in your browser";
  await expect(rowsIn(page)).toHaveCount(5);
  expect(await heard()).toEqual([
    `${long}, Failed after 12 min 34 s, Required, CI, ${out}`,
    `unit tests, Failed after 2 min 10 s, Not required, Nightly, ${out}`,
    `new kind, Unknown, CI, ${out}`,
    `build, Running for 3 min, Required, Release, ${out}`,
    `build, Running for 3 min, Not required, CI, ${out}`,
  ]);
  // It is cut in the middle, and never because of that outside of its row.
  const name = rowsIn(page).first().locator(".pr-name");
  const fits = await name.evaluate((it) => it.scrollWidth <= it.clientWidth);
  expect(fits).toBe(true);

  const passed = pane(page).getByRole("button", { name: "2 passed" });
  await expect(passed).toHaveAttribute("aria-expanded", "false");
  await expect(pane(page)).not.toContainText("lint");
  await passed.click();
  await expect(
    pane(page).getByRole("list", { name: "2 passed" }).getByRole("listitem"),
  ).toHaveCount(2);
  await pane(page).getByRole("button", { name: "1 skipped" }).click();
  await expect(rowsIn(page)).toHaveCount(8);
});

test("200 checks: they scroll in the drawer, and the arrows go through them", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk } = it;
  it.status = () =>
    read("200 checks failed", {
      checks: checksOf(
        Array.from({ length: 200 }, (_, at) => check("fail", `check ${at}`)),
        { more: "240 checks in all. These are the ones that matter most." },
      ),
    });
  await it.open(1024, 700);
  await expect(rowsIn(page)).toHaveCount(200);
  const sizes = await page.evaluate(() => {
    const list = document.querySelector(".pr") as HTMLElement;
    return {
      scrolls: list.scrollHeight > list.clientHeight * 5,
      isInside: list.getBoundingClientRect().bottom <= innerHeight,
      page: document.documentElement.scrollHeight <= innerHeight,
      wide: list.scrollWidth <= list.clientWidth,
    };
  });
  expect(sizes).toEqual({
    scrolls: true,
    isInside: true,
    page: true,
    wide: true,
  });
  // From the tab to what it shows, and to the end of it.
  await prTab(page).focus();
  await desk.press("ArrowDown");
  await expect(pane(page).locator("a.pr-title")).toBeFocused();
  await desk.press("ArrowDown", "ArrowDown");
  await expect(rowsIn(page).nth(1)).toBeFocused();
  await desk.press("ArrowUp");
  await expect(rowsIn(page).first()).toBeFocused();
  await desk.press("End");
  await expect(rowsIn(page).last()).toBeFocused();
  await expect(rowsIn(page).last()).toBeInViewport();
  await desk.press("Home");
  await expect(pane(page).locator("a.pr-title")).toBeInViewport();
});

// Where it leads ---------------------------------------------------------------------

test("row_click_opens_link_safely: a click opens the address that was on display, and only that", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  const bad = {
    plain: "http://github.com/acme/shop/runs/1",
    script: "javascript:document.title='x'",
    file: "file:///etc/hosts",
    user: "https://github.com@evil.example/x",
    number: "https://127.0.0.1/x",
    long: `https://github.com/${"x".repeat(3_000)}`,
  };
  const strange = "https://ci.xn--gthub-n4a.com/runs/3";
  it.status = () =>
    read("8 checks failed", {
      checks: checksOf([
        check("fail", "usual", {
          link: link("https://github.com/acme/shop/runs/1"),
        }),
        check("fail", "own", { link: link("https://ci.example.com/runs/2") }),
        check("fail", "strange", { link: link(strange) }),
        ...Object.entries(bad).map(([name, address]) =>
          check("fail", name, { link: { address, host: "github.com" } }),
        ),
        check("fail", "none", { link: null }),
      ]),
    });
  await it.open();
  const opened = await it.opened();
  const row = (name: string) => rowsIn(page).filter({ hasText: name });
  await expect(rowsIn(page)).toHaveCount(10);
  for (const name of [...Object.keys(bad), "none"]) {
    await expect(row(name), name).toHaveJSProperty("tagName", "DIV");
    await row(name).click();
  }
  // Another site is there to read all the time, and the usual one on the way there.
  await expect(row("own")).toContainText("ci.example.com");
  await expect(row("usual").locator(".pr-host-name")).toBeHidden();
  await row("usual").hover();
  await expect(row("usual").locator(".pr-host-name")).toBeVisible();
  await row("usual").click();
  await row("own").click();
  await pane(page).locator("a.pr-title").click();
  const all = [
    "https://github.com/acme/shop/runs/1",
    "https://ci.example.com/runs/2",
    "https://github.com/acme/shop/pull/482",
  ];
  await expect.poll(opened).toEqual(all);

  // With letters that can look like others it asks first.
  const dialog = page.getByRole("dialog");
  await row("strange").click();
  await expect(dialog).toContainText("letters of another script");
  await expect(dialog.getByRole("textbox")).toHaveValue(strange);
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  await row("strange").click({ button: "middle" });
  await expect(dialog).toBeVisible();
  expect(await opened()).toEqual(all);
  await dialog.getByRole("link").click();
  await expect.poll(opened).toEqual([...all, strange]);

  // Nobody clicked here.
  await row("usual").evaluate((it: HTMLElement) => it.click());
  await expect(row("usual")).toBeVisible();
  expect(await opened()).toHaveLength(4);
});

// What it can do, and what it says when it can't --------------------------------------

test("the notice: nobody is asked before a click, and one click turns it on", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  await it.open();
  const drawer = drawerOf(page);
  await expect(drawer).toContainText(NOTICE);
  await expect(drawer).toContainText("about once a minute");
  expect(new Set(it.asked())).toEqual(new Set(["pr.status"]));
  await expect(drawer.locator(".drawer-part").getByRole("button")).toHaveCount(
    1,
  );
  expect(await violations(page)).toEqual([]);

  it.turnedOn = failedOnes;
  await drawer
    .getByRole("button", { name: "Turn on for this project" })
    .click();
  await expect(prButton(page)).toHaveText("2 failed");
  await expect(firstLine(page)).toHaveText("2 checks failed");
  const { calls } = it.between;
  const on = calls.filter(({ method }) => method === "project.set_pr_status");
  expect(on.map(({ params }) => params)).toEqual([
    { id: it.desk.project, on: true },
  ]);
});

test("no_click_no_switch: a script in the page can't turn it on", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk } = it;
  await it.open();
  const button = drawerOf(page).getByRole("button", {
    name: "Turn on for this project",
  });
  await expect(button).toBeVisible();
  // The click on the tab counts for one thing, and for a few seconds.
  const turnOn = () =>
    page.evaluate(
      (id) => window.goober.invoke("project.set_pr_status", { id, on: true }),
      desk.project,
    );
  await turnOn();
  it.status = () => OFF;
  it.between.calls.length = 0;
  expect(await turnOn()).toMatchObject({ error: { code: "no_click" } });
  await button.evaluate((it: HTMLElement) => it.click());
  await expect(drawerOf(page)).toContainText("Click it once more");
  expect(it.asked()).not.toContain("project.set_pr_status");
  expect(it.asked()).not.toContain("pr.watch");
  // To turn it off takes none.
  const off = await page.evaluate(
    (id) => window.goober.invoke("project.set_pr_status", { id, on: false }),
    desk.project,
  );
  expect(off).toHaveProperty("result");
});

test("only what it says can be done with it, and none of it changes anything at GitHub", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  it.status = failedOnes;
  await it.open();
  await expect(rowsIn(page)).toHaveCount(5);
  const all = drawerOf(page)
    .locator(".drawer-part")
    .locator(
      'a, button, input, select, textarea, summary, [tabindex]:not([tabindex="-1"]), [contenteditable], [role="button"], [role="menuitem"], [role="checkbox"]',
    );
  const names = await all.evaluateAll((them) =>
    them.map((it) =>
      it.matches("a") ? `to ${(it as HTMLAnchorElement).href}` : it.textContent,
    ),
  );
  expect(names).toEqual([
    "to https://github.com/acme/shop/pull/482",
    "to https://github.com/acme/shop/actions/runs/7/job/20",
    "to https://ci.example.com/acme/shop/runs/99",
    "to https://github.com/acme/shop/actions/runs/7/job/16",
    "to https://github.com/acme/shop/actions/runs/7/job/20",
    "4 passed",
    "1 skipped",
    "Look again",
  ]);
  await page.getByRole("button", { name: "Look again" }).click();
  await expect(page.getByRole("button", { name: "Looking…" })).toBeVisible();
  it.becomes(allPassed);
  await expect(page.getByRole("button", { name: "Look again" })).toBeVisible();
  it.refreshed = { started: false, wait_ms: 60_000 };
  await page.getByRole("button", { name: "Look again" }).click();
  await expect(drawerOf(page)).toContainText("You can look again in a moment.");
  expect(new Set(it.asked())).toEqual(
    new Set(["pr.status", "pr.watch", "pr.refresh"]),
  );
});

test("what is missing: each has its own sentence, and what helps is there as text", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  it.status = allPassed;
  await it.open();
  const cannot = drawerOf(page).locator(".pr-cannot");
  const seen = new Set<string>();
  for (const code of [
    "gh_not_found",
    "gh_too_old",
    "gh_not_safe",
    "gh_not_signed_in",
  ]) {
    const status = problem(code);
    it.becomes(() => status);
    const { message } = (status as { problem: { message: string } }).problem;
    await expect(cannot).toContainText(message);
    await expect(firstLine(page)).toHaveText(
      "Goober can't see the pull request",
    );
    await expect(prButton(page)).toHaveText("Unknown");
    await expect(cannot.getByRole("button")).toHaveText(["Look again"]);
    await expect(cannot.getByRole("link")).toHaveCount(0);
    seen.add(await cannot.innerText());
  }
  for (const code of ["no_remote", "remote_not_github", "no_branch"]) {
    const status = problem(code, null);
    it.becomes(() => status);
    const { message } = (status as { problem: { message: string } }).problem;
    await expect(cannot).toContainText(message);
    await expect(firstLine(page)).toHaveText("No pull request to look for");
    await expect(prButton(page)).toHaveCount(0);
    seen.add(await cannot.innerText());
  }
  expect(seen.size).toBe(7);
  it.becomes(noneYet);
  await expect(firstLine(page)).toHaveText("No pull request yet");
  await expect(pane(page)).toContainText("No pull request for this branch in");
});

test("commit_from_there: where there is none yet, the changes can become one", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk } = it;
  const { ws } = it.between;
  const { path } = (await ws.call("project.get", { id: desk.project }))
    .workspace;
  if (path === null || path === "purged") throw new Error("no folder");
  await put(path.text, "src/cart.ts", "export const cart = [];\n");
  it.status = noneYet;
  await it.open();
  await expect(firstLine(page)).toHaveText("No pull request yet");
  const name = "Commit and open a pull request";
  await drawerOf(page).getByRole("button", { name }).click();
  await expect(page.getByRole("dialog", { name })).toBeVisible();
  await page.keyboard.press("Escape");
  expect(await violations(page)).toEqual([]);
});

test("the settings: the same switch is there, and says what it does before", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  await toSize(between.ws, 1024, 700);
  await between.ws.open("projects", "project", desk.project, "settings");
  const box = page.getByRole("checkbox", { name: /^Show pull requests/ });
  await expect(box).not.toBeChecked();
  const row = page.locator(".row.toggle", { has: box });
  await expect(row).toContainText(NOTICE);
  it.turnedOn = allPassed;
  await box.click();
  await expect(box).toBeChecked();
  await expect(row).not.toContainText(NOTICE);
  await expect(row).toContainText("about once a minute");
  // The page of the settings asks GitHub nothing.
  expect(new Set(it.asked())).toEqual(
    new Set(["pr.status", "project.set_pr_status"]),
  );
  expect(await violations(page)).toEqual([]);
  await box.click();
  await expect(box).not.toBeChecked();
});

// How old it is ----------------------------------------------------------------------

test("stale_never_fresh: what is old says so, and has no color and no other mark", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  it.status = allPassed;
  await it.open();
  const markOf = () => firstLine(page).locator(".pr-mark");
  const colorOf = () => markOf().evaluate((it) => getComputedStyle(it).color);
  const soft = () =>
    page.evaluate(() => {
      const it = document.createElement("i");
      it.style.color = "var(--color-ink-soft)";
      document.body.append(it);
      const { color } = getComputedStyle(it);
      it.remove();
      return color;
    });
  await expect(markOf()).toHaveAttribute("data-mark", "passed");
  await expect.poll(colorOf).not.toBe(await soft());

  it.becomes(() => oldOne());
  await expect(markOf()).toHaveAttribute("data-mark", "old");
  await expect.poll(colorOf).toBe(await soft());
  await expect(prButton(page)).toHaveText(
    // Right after midnight it was yesterday.
    /^Passed (yesterday )?at \d+:\d\d [AP]M$/,
  );
  await expect(prButton(page)).toHaveAccessibleName(
    /Updated (yesterday )?at \d+:\d\d/,
  );
  await expect(pane(page)).toHaveAccessibleName(
    /checks passed\. Updated (yesterday )?at \d/,
  );
  await expect(pane(page)).toContainText("took too long");
  // Once is enough, and there it says why.
  const times = () => drawerOf(page).getByText(/^Updated /);
  await expect(times()).toHaveCount(1);
  await expect(times()).toHaveText(/^Updated at \d/);

  it.becomes(earlierCommit);
  await expect(times()).toHaveCount(1);
  await expect(prButton(page)).toHaveText("Passed, earlier commit");
  await expect(pane(page)).toContainText(
    "Your folder has commits that are not on GitHub yet.",
  );
  await expect(pane(page)).not.toHaveAttribute("data-sure");

  // Nobody can say when this is from, so nobody says that it is so.
  it.becomes(() => read("All 9 checks passed", { freshness: { read_at: 0 } }));
  await expect(prButton(page)).toHaveText("Looking");
  await expect(drawerOf(page)).not.toContainText("passed");
});

for (const [name, leave, back] of [
  [
    "wake",
    (it: PullRequests) => power(it, "suspend"),
    (it: PullRequests) => power(it, "resume"),
  ],
  [
    "a hidden window",
    (it: PullRequests) => show(it, "hidden"),
    (it: PullRequests) => show(it, "visible"),
  ],
] as const)
  test(`ask_again: after ${name} what was read is from before, until the new answer is in`, async ({
    pulls,
  }) => {
    const it = await pulls();
    const { page } = it;
    it.status = allPassed;
    await it.open();
    await expect(pane(page)).toHaveAttribute("data-sure");
    await leave(it);
    // Already now, so that the first thing that is drawn after it is not a lie.
    await expect(prButton(page)).toHaveText(/^Passed at /);
    await expect(pane(page)).not.toHaveAttribute("data-sure");
    await expect.poll(() => it.asked().at(-1)).toBe("pr.unwatch");
    const release = hold(it);
    it.status = failedOnes;
    const before = it.between.asked("pr.status");
    await back(it);
    await expect
      .poll(() => it.between.asked("pr.status"))
      .toBeGreaterThan(before);
    await expect(prButton(page)).toHaveText(/^Passed at /);
    await expect(firstLine(page).locator(".pr-mark")).toHaveAttribute(
      "data-mark",
      "old",
    );
    release();
    await expect(prButton(page)).toHaveText("2 failed");
    await expect(pane(page)).toHaveAttribute("data-sure");
    await expect.poll(() => it.asked()).toContain("pr.watch");
  });

test("ask_again: on coming to the front the color goes at once, and the rest when it takes long", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page } = it;
  it.status = allPassed;
  await it.open();
  await expect(pane(page)).toHaveAttribute("data-sure");
  const release = hold(it);
  it.status = failedOnes;
  const atOnce = await page.evaluate(async () => {
    window.dispatchEvent(new Event("focus"));
    // As soon as anything is drawn again.
    await new Promise(requestAnimationFrame);
    return document.querySelector(".pr-button")?.hasAttribute("data-sure");
  });
  expect(atOnce).toBe(false);
  await expect(prButton(page)).toHaveText(/^Passed at /);
  release();
  await expect(prButton(page)).toHaveText("2 failed");
  await expect(prButton(page)).toHaveAttribute("data-sure");
});

// When GitHub is asked ----------------------------------------------------------------

test("watch_only_while_seen: once for a project, and only while somebody can see it", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  it.status = allPassed;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await expect(prButton(page)).toBeVisible();
  const watches = () => it.asked().filter((it) => it !== "pr.status");
  await expect.poll(watches).toEqual(["pr.watch"]);
  const { calls } = between;
  // The other way around the engine would refuse it.
  const at = (method: string) =>
    calls.findIndex((call) => call.method === method);
  expect(at("events.subscribe")).toBeGreaterThanOrEqual(0);
  expect(at("events.subscribe")).toBeLessThan(at("pr.watch"));
  const first = calls[at("pr.watch")];
  expect(first?.params).toEqual({ folder_id: it.folder, checks_shown: false });

  // Another session of the same project goes on with the same one.
  const { id } = await between.ws.call("session.create", {
    project_id: desk.project,
    title: "Second",
  });
  await between.ws.open("projects", "session", id);
  await expect(prButton(page)).toHaveText("Passed");
  await desk.show();
  await expect(prButton(page)).toHaveText("Passed");
  expect(watches()).toEqual(["pr.watch"]);

  // The list of checks is on display as well, and then only the button.
  await toggle(desk);
  await prTab(page).click();
  await expect.poll(watches).toEqual(["pr.watch", "pr.watch"]);
  expect(calls.findLast(({ method }) => method === "pr.watch")?.params).toEqual(
    { folder_id: it.folder, checks_shown: true },
  );
  await show(it, "hidden");
  await expect.poll(() => watches().at(-1)).toBe("pr.unwatch");
  await show(it, "visible");
  await expect.poll(() => watches().at(-1)).toBe("pr.watch");
  // Somewhere else in the app nobody sees it.
  await between.ws.open("agents");
  await expect.poll(() => watches().at(-1)).toBe("pr.unwatch");
});

test("watch_only_while_seen: nobody asks for a project without a folder", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  it.status = allPassed;
  let hasFolder = false;
  between.changed = (method, result) =>
    method === "workspace.folders" && !hasFolder ? [] : result;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await desk.shows("[Payment step, Session]");
  await expect
    .poll(() => between.asked("workspace.folders"))
    .toBeGreaterThan(0);
  await expect(buttonOf(page)).toHaveCount(0);
  await expect(prButton(page)).toHaveCount(0);
  await between.ws.open("agents");
  expect(it.asked()).toEqual([]);

  // The same with one, so that it is not for another reason.
  await desk.show();
  hasFolder = true;
  between.tell(changed((await seqOf(desk)) + 1, desk.project));
  await expect(prButton(page)).toHaveText("Passed");
  await expect.poll(() => it.asked()).toContain("pr.watch");
});

test("check_makes_no_noise: a check that fails changes the button, and nothing else", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  it.status = someRun;
  await toSize(between.ws, 1440, 900);
  await desk.show();
  await expect(prButton(page)).toHaveText("5 of 9 done");
  const around = () =>
    page.evaluate(() => {
      const copy = document.body.cloneNode(true) as HTMLElement;
      copy.querySelector(".pr-button")?.remove();
      return [document.title, copy.innerHTML];
    });
  // What the app asks for when it opens has all come by then.
  await expect(async () => {
    const calls = between.calls.length;
    await page.waitForTimeout(500);
    expect(between.calls).toHaveLength(calls);
  }).toPass();
  const before = await around();
  between.calls.length = 0;
  it.becomes(failedOnes);
  await expect(prButton(page)).toHaveText("2 failed");
  expect(await around()).toEqual(before);
  expect(await page.locator("[data-waiting]").count()).toBe(0);
  // The app reads the inbox by itself now and then. It has the same as before.
  const others = between.calls
    .map(({ method }) => method)
    .filter((it) => it !== "pr.status" && it !== "inbox.items");
  expect(others).toEqual([]);
});

// For everybody ------------------------------------------------------------------------

test("it can be used with the keys alone, and nothing is wrong with it for a screen reader", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  it.status = failedOnes;
  await it.open();
  await expect(rowsIn(page)).toHaveCount(5);
  await expectReachable(page);
  const opened = await it.opened();
  await prTab(page).focus();
  await desk.press("ArrowDown", "ArrowDown", "Enter");
  await expect
    .poll(opened)
    .toEqual(["https://github.com/acme/shop/actions/runs/7/job/20"]);
  await desk.press("End", "Enter");
  await expect(
    pane(page).getByRole("button", { name: "1 skipped" }),
  ).toHaveAttribute("aria-expanded", "true");

  for (const palette of ["charcoal", "paper", "high_contrast"] as const) {
    await between.ws.call("settings.set", {
      key: "look.palette",
      value: palette,
    });
    for (const status of [failedOnes, conflicts, noneYet, () => oldOne()]) {
      it.becomes(status);
      await expect(firstLine(page)).toBeVisible();
      expect(await violations(page), palette).toEqual([]);
    }
  }
});

test("a small window with large text: all of it fits, and nothing is cut without a trace", async ({
  pulls,
}) => {
  const it = await pulls();
  const { page, desk, between } = it;
  it.status = failedOnes;
  await between.ws.call("settings.set", { key: "look.size", value: 22 });
  await toSize(between.ws, 860, 600);
  await desk.show();
  await prButton(page).click();
  await expect(rowsIn(page)).toHaveCount(5);
  const outside = await page.evaluate(() => {
    const bar = document.querySelector(".top-bar") as HTMLElement;
    const drawer = document.querySelector(".drawer") as HTMLElement;
    const inside = (all: Iterable<Element>, around: DOMRect) =>
      [...all]
        .map((it) => [it.className, it.getBoundingClientRect()] as const)
        .filter(([, it]) => it.width > 0 && it.height > 0)
        .filter(([, it]) => it.left < around.left || it.right > around.right)
        .map(([name]) => name);
    return [
      ...inside(bar.querySelectorAll("button, a"), bar.getBoundingClientRect()),
      ...inside(
        drawer.querySelectorAll(".pr *:not(.unseen), .pr-foot *"),
        drawer.getBoundingClientRect(),
      ),
    ];
  });
  expect(outside).toEqual([]);
  // Where the drawer is narrowest, the part that is open has its name on one line,
  // and the others have their name or their sign.
  await edgeOf(page).focus();
  await desk.press("Shift+ArrowRight");
  await expect(edgeOf(page)).toHaveAttribute("aria-valuenow", "280");
  // The row is measured with the next picture that is drawn.
  const names = () =>
    page.evaluate(() => {
      const close = document.querySelector(".drawer-close") as HTMLElement;
      const end = close.getBoundingClientRect().left;
      return [...document.querySelectorAll(".drawer-tab")].map((tab) => {
        const name = tab.querySelector(".drawer-tab-name") as HTMLElement;
        const words = document.createRange();
        words.selectNodeContents(name);
        const { left, right } = tab.getBoundingClientRect();
        const lines = [...words.getClientRects()];
        const isInside = lines.every(
          (it) => it.left >= left && it.right <= Math.min(right, end),
        );
        const isSign =
          tab.ariaSelected === "false" &&
          name.clientWidth === 1 &&
          tab.querySelector(".icon")?.checkVisibility() === true;
        return `${tab.textContent}: ${isSign || (lines.length === 1 && isInside)}`;
      });
    });
  await expect
    .poll(names)
    .toEqual(["Files: true", "Changes: true", "Pull request: true"]);
  await expect(
    page.getByRole("button", { name: "Look again" }),
  ).toBeInViewport();
  expect(await violations(page)).toEqual([]);
});

test("what others wrote is text, whatever is in it", async ({ pulls }) => {
  const it = await pulls();
  const { page } = it;
  const bad =
    '<img src=x onerror="document.title=1">\u202Egnp.exe\n[a](https://x.example)';
  it.status = () =>
    read("1 check failed", {
      pull_request: pullRequest({ title: bad, base: bad }),
      checks: checksOf([
        check("fail", bad, { workflow: bad, description: bad }),
      ]),
    });
  await it.open();
  await expect(rowsIn(page)).toHaveCount(1);
  const drawer = drawerOf(page).locator(".drawer-part");
  await expect(drawer.locator("img")).toHaveCount(0);
  await expect(drawer.getByRole("link")).toHaveCount(2);
  expect(await drawer.innerText()).not.toContain("\u202E");
  await expect(rowsIn(page)).toContainText("<U+202E>");
  // It is in nothing that is seen outside of the drawer.
  await expect(prButton(page)).toHaveAccessibleName(
    /^Pull request: 1 failed\. 1 check failed\. Updated [^.]*$/,
  );
});
