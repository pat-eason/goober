// "How Goober works": the page that explains the app's own words, its pictures, and
// every way to it. What a picture is at is read from the page itself. Nothing here
// waits for a certain time: a picture is over when it says so.

import type { Locator, Page } from "@playwright/test";
import {
  PALETTE_NAMES,
  type PaletteName,
} from "../src/renderer/appearance/tokens/palettes.ts";
import { onBranch } from "./drawer.ts";
import {
  checkout,
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** Each idea by its address: its heading, where its button leads, and what it answers. */
const IDEAS: [id: string, name: string, leads: RegExp, asks: string][] = [
  [
    "change",
    "From question to change",
    /^#\/home$/,
    "How does a question become a change?",
  ],
  ["channel", "Channel", /^#\/projects$/, "What is a channel?"],
  ["project", "Project", /^#\/projects\/new-project$/, "What is a project?"],
  [
    "session",
    "Session",
    /^#\/(projects\/new-session|home)/,
    "What is a session?",
  ],
  [
    "checkout",
    "Your checkout and the project's folder",
    /^#\/settings\/workspaces$/,
    "What happens to my own checkout?",
  ],
  ["agents", "Agents", /^#\/agents/, "What is an agent?"],
  [
    "coding-tools",
    "Coding tools",
    /^#\/settings\/tools$/,
    "What is a coding tool?",
  ],
  ["plan", "The plan", /^#\/projects$/, "What is a plan?"],
  ["threads", "Threads", /^#\/projects$/, "What is a thread?"],
  ["waiting", "What waits for you", /^#\/home$/, "Where is what waits for me?"],
  [
    "at-and-slash",
    "@ and /",
    /^#\/(projects\/new-session|home)/,
    "What are @ and / for?",
  ],
];
const PALETTES = Object.keys(PALETTE_NAMES) as PaletteName[];

const hash = (page: Page) => page.evaluate(() => location.hash);
const heading = (page: Page, name: string): Locator =>
  page.locator(".guide").getByRole("heading", { level: 2, name, exact: true });
const pictures = (page: Page): Locator => page.locator(".picture");
const stage = (picture: Locator): Locator => picture.locator(".picture-stage");
const says = (picture: Locator): Locator => picture.getByRole("status");
const button = (picture: Locator): Locator => picture.getByRole("button");

/** Whoever was here before sees the page without anything that plays by itself. */
async function open(ws: Workspace, ...idea: string[]): Promise<Page> {
  await ws.page.evaluate(() => localStorage.setItem("guide.was-here", "yes"));
  await ws.open("guide", ...idea);
  return ws.page;
}

const motion = (page: Page, reducedMotion: "reduce" | "no-preference") =>
  page.emulateMedia({ reducedMotion });

/** Everything that the user has, as the engine tells it. */
const everything = async (ws: Workspace): Promise<string> =>
  JSON.stringify([
    await ws.call("channel.list", {}),
    await ws.call("project.list", {}),
    await ws.call("session.list", {}),
    await ws.call("agent.list", {}),
    await ws.call("settings.get", {}),
    await ws.requests(),
  ]);

interface Seen {
  /** What a picture was at, and what was then not where it is without playing. */
  steps: { at: string; moved: string[] }[];
}

/** Writes down each step of this picture from now on, with the layout at it. */
const watch = (picture: Locator) =>
  picture.evaluate((picture: HTMLElement) => {
    const seen = window as unknown as Seen;
    seen.steps = [];
    // The line itself has another text at each step. Its room stays.
    const all = document.querySelectorAll<HTMLElement>(
      ".guide *:not([role=status], svg, svg *)",
    );
    // A part comes from a little below, and nothing makes room for that. A picture
    // also stays in view while the page is scrolled. So where everything belongs is
    // measured without either.
    const settled = new CSSStyleSheet();
    settled.replaceSync(
      `.guide * { translate: none !important; transition: none !important; }
      .guide :is(.picture, .picture-stage, .picture-caption) {
        position: static !important;
      }`,
    );
    const places = () => {
      document.adoptedStyleSheets.push(settled);
      const page = document.querySelector(".guide")?.getBoundingClientRect();
      const boxes = [...all].map((it) => {
        const { left, top, width, height } = it.getBoundingClientRect();
        const from = [left - (page?.left ?? 0), top - (page?.top ?? 0)];
        return [...from, width, height].map((px) => px.toFixed(1)).join();
      });
      document.adoptedStyleSheets.pop();
      return boxes;
    };
    const before = places();
    new MutationObserver(() => {
      const at = picture.dataset.at ?? "";
      if (seen.steps.at(-1)?.at === at) return;
      const now = places();
      const moved = [...all].flatMap((it, each) =>
        now[each] === before[each]
          ? []
          : [`${it.className || it.tagName} ${before[each]} > ${now[each]}`],
      );
      seen.steps.push({ at, moved });
    }).observe(picture, { attributes: true, attributeFilter: ["data-at"] });
  });
const steps = (page: Page) =>
  page.evaluate(() => (window as unknown as Seen).steps);

const numbered = (count: number): string[] =>
  Array.from({ length: count }, (_, at) => String(at));
const countOf = (picture: Locator): Promise<number> =>
  picture.locator(".picture-stops > span").count();

/**
 * Plays this picture, and what it waits for never comes: it stays at its first step
 * until somebody stops it. Says what it waits for.
 */
const playHeld = (picture: Locator): Promise<number[]> =>
  button(picture).evaluate((button: HTMLElement) => {
    const { setTimeout, clearTimeout } = window;
    const its: number[] = [];
    const givenUp: number[] = [];
    const never = () => its.push(-1 - its.length) && (its.at(-1) as number);
    Object.assign(window, { setTimeout: never });
    button.click();
    Object.assign(window, {
      setTimeout,
      givenUp,
      clearTimeout: (id: number) => {
        givenUp.push(id);
        clearTimeout(id);
      },
    });
    return its;
  });
const givenUp = (page: Page): Promise<number[]> =>
  page.evaluate(() => (window as unknown as { givenUp: number[] }).givenUp);

// The page ---------------------------------------------------------------------------

test("ideas_page: each idea has a sentence, the example and a way that changes nothing", async ({
  ws,
}) => {
  test.slow();
  await ws.answered();
  const page = await open(ws);
  await expect(page.locator("main h1")).toHaveText("How Goober works");
  await expect(
    page.locator(".guide").getByRole("heading", { level: 2 }),
  ).toHaveText(IDEAS.map(([, name]) => name));
  await expect(
    page.getByRole("navigation", { name: "Ideas" }).getByRole("link"),
  ).toHaveText(IDEAS.map(([, name]) => name));

  const before = await everything(ws);
  for (const [id, name, leads] of IDEAS) {
    await open(ws, id);
    const idea = page.getByRole("region", { name, exact: true });
    await expect(idea.locator(".idea-says")).toHaveText(/^\S.*\.$/);
    await expect(idea.locator(".idea-example")).toHaveText(/In the example\S/);
    const lines = await idea.getByRole("listitem").count();
    expect(lines, name).toBeGreaterThan(0);
    expect(lines, name).toBeLessThanOrEqual(3);
    // The one way of this idea. It is a link, so it can only lead somewhere.
    await expect(idea.getByRole("link")).toHaveCount(1);
    await idea.getByRole("link").click();
    await expect.poll(() => hash(page), name).toMatch(leads);
    await expect(page.locator("main h1")).toBeVisible();
    await expect(page.locator(".guide")).toHaveCount(0);
  }
  expect(await everything(ws)).toBe(before);
});

test("ideas_found: from the menu, the strip and the page itself, with the focus on it", async ({
  ws,
}) => {
  await ws.answered();
  const { page } = ws;
  await motion(page, "reduce");
  const choose = () =>
    ws.goober.app.evaluate(({ Menu }) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById("guide");
      item?.click();
      return item?.label;
    });
  expect(await choose()).toBe("How Goober works");
  await expect.poll(() => hash(page)).toBe("#/guide");
  await expect(page.locator("main h1")).toBeFocused();
  // Out of an idea it leads to the beginning again.
  await open(ws, "threads");
  await expect(heading(page, "Threads")).toBeFocused();
  await choose();
  await expect(page.locator("main h1")).toBeFocused();
  await expect(page.locator("main h1")).toBeInViewport();
  // And out of the search, which would hide where it went.
  await ws.open("agents");
  await page.keyboard.press("Meta+K");
  const search = page.getByRole("dialog", { name: "Search" });
  await expect(search).toBeVisible();
  await choose();
  await expect(search).toHaveCount(0);
  await expect(page.locator("main h1")).toHaveText("How Goober works");

  await ws.open("home");
  const strip = page.getByRole("navigation", { name: "Goober" });
  await expect(strip.getByRole("link").nth(-2)).toHaveAccessibleName(
    "How Goober works",
  );
  await strip.getByRole("link", { name: "How Goober works" }).click();
  await expect.poll(() => hash(page)).toBe("#/guide");
  await expect(
    strip.getByRole("link", { name: "How Goober works" }),
  ).toHaveAttribute("aria-current", "page");

  // Each idea in the list at the top. The same one twice leads there twice.
  const list = page.getByRole("navigation", { name: "Ideas" });
  for (const [id, name] of IDEAS)
    for (const _ of ["once", "and again"]) {
      await list.getByRole("link", { name, exact: true }).click();
      await expect.poll(() => hash(page)).toBe(`#/guide/${id}`);
      await expect(heading(page, name)).toBeFocused();
      await expect(heading(page, name)).toBeInViewport();
    }
  // An address that nobody has is the page from its beginning.
  await ws.open("guide", "nothing-like-that");
  await expect(page.locator("main h1")).toHaveText("How Goober works");
});

test("ideas_found: the search leads straight to an idea", async ({ ws }) => {
  await ws.answered();
  const { page } = ws;
  await motion(page, "reduce");
  const search = page.getByRole("dialog", { name: "Search" });
  const find = async (words: string) => {
    await ws.open("home");
    await page.keyboard.press("Meta+K");
    await search.getByRole("combobox").fill(words);
  };
  for (const words of ["help", "how", "guide"]) {
    await find(words);
    await expect(
      search.getByRole("option", { selected: true }),
      words,
    ).toContainText("How Goober works");
    await page.keyboard.press("Enter");
    await expect(page.locator("main h1")).toHaveText("How Goober works");
  }
  for (const [words, asks, name] of [
    ["what is a channel", "What is a channel?", "Channel"],
    ["side question", "What is a thread?", "Threads"],
    ["at sign", "What are @ and / for?", "@ and /"],
  ] as const) {
    await find(words);
    await expect(
      search.getByRole("option", { selected: true }),
      words,
    ).toContainText(asks);
    await page.keyboard.press("Enter");
    await expect(heading(page, name), words).toBeFocused();
    await expect(heading(page, name)).toBeInViewport();
  }
  // Each is there by its name. Where a place has that name too, that one is first.
  for (const [, name, , asks] of IDEAS) {
    await find(name);
    await search.getByRole("option").filter({ hasText: asks }).click();
    await expect(heading(page, name), name).toBeFocused();
    await expect(heading(page, name)).toBeInViewport();
  }
});

test("ideas_found: from each screen that is empty, and from the form for a project", async ({
  ws,
}) => {
  const { page } = ws;
  await motion(page, "reduce");
  const links: [place: string[], asks: string, name: string][] = [
    [["projects"], "What is a channel?", "Channel"],
    [["agents"], "What is an agent?", "Agents"],
    [["terminals"], "What is a coding tool?", "Coding tools"],
    [["projects", "new-project"], "What is a project?", "Project"],
  ];
  for (const [place, asks, name] of links) {
    await ws.open(...place);
    await page.getByRole("link", { name: asks }).click();
    await expect(heading(page, name), asks).toBeFocused();
    await expect(heading(page, name)).toBeInViewport();
    await page.goBack();
    await expect(page.getByRole("link", { name: asks })).toBeVisible();
  }
  // What is left to set up has all of it.
  await ws.open("home");
  await page
    .locator("main")
    .getByRole("link", { name: "How Goober works" })
    .click();
  await expect(page.locator("main h1")).toHaveText("How Goober works");
});

test("ideas_found: whoever looks up what a project is finds the name they typed again", async ({
  ws,
}) => {
  await ws.answered();
  const { page } = ws;
  await motion(page, "reduce");
  await ws.call("repository.add", { main_path: await checkout(ws, "shop") });
  await ws.open("projects", "new-project");
  const name = page.getByRole("textbox", { name: "Project name" });
  await name.fill("Gift cards");
  await page.getByRole("link", { name: "What is a project?" }).click();
  await expect(heading(page, "Project")).toBeFocused();
  await page.goBack();
  await expect(name).toHaveValue("Gift cards");
  // Once: the next project begins anew.
  await ws.open("home");
  await ws.open("projects", "new-project");
  await expect(name).not.toHaveValue("Gift cards");
});

// The pictures -----------------------------------------------------------------------

test("pictures_drawn: each plays once, says each step, and nothing is pushed around", async ({
  ws,
}) => {
  test.slow();
  const page = await open(ws);
  await motion(page, "no-preference");
  await expect(pictures(page)).toHaveCount(5);
  for (const picture of await pictures(page).all()) {
    const all = await says(picture).innerText();
    await expect(button(picture)).toHaveAccessibleName(/^Play, [5-8] seconds$/);
    const count = await countOf(picture);
    await watch(picture);
    await button(picture).click();
    await expect(button(picture)).toHaveAccessibleName("Stop");
    await expect
      .poll(async () => (await steps(page)).map(({ at }) => at))
      .toEqual([...numbered(count), "still"]);
    for (const { at, moved } of await steps(page))
      expect(moved, `${all} At ${at}.`).toEqual([]);
    await expect(says(picture)).toHaveText(all);
    await expect(button(picture)).toHaveAccessibleName(
      /^Play again, [5-8] seconds$/,
    );
    await expect(button(picture)).toBeFocused();
  }
});

test("pictures_drawn: one can be stopped, gives way to another, and ends with the page", async ({
  ws,
}) => {
  const page = await open(ws);
  await motion(page, "no-preference");
  const [first, second] = [pictures(page).first(), pictures(page).nth(1)];
  await button(first).click();
  await expect(first).toHaveAttribute("data-at", /\d/);
  await page.keyboard.press("Enter");
  await expect(first).toHaveAttribute("data-at", "still");
  await expect(button(first)).toHaveAccessibleName(/^Play, /);

  await page.keyboard.press("Enter");
  await expect(first).toHaveAttribute("data-at", /\d/);
  await button(second).click();
  await expect(second).toHaveAttribute("data-at", /\d/);
  await expect(first).toHaveAttribute("data-at", "still");
  // It was stopped, and has not come to its end.
  await expect(button(first)).toHaveAccessibleName(/^Play, /);

  // What it waits for next is given up as soon as the page is left.
  await button(second).click();
  await expect(second).toHaveAttribute("data-at", "still");
  expect(await playHeld(second)).toEqual([-1]);
  await expect(second).toHaveAttribute("data-at", "0");
  await ws.open("agents");
  await expect(pictures(page)).toHaveCount(0);
  expect(await givenUp(page)).toContain(-1);

  await ws.open("guide");
  for (const picture of await pictures(page).all())
    await expect(picture).toHaveAttribute("data-at", "still");
});

test("pictures_drawn: the first one plays by itself the first time, and never again", async ({
  ws,
}) => {
  const { page } = ws;
  await motion(page, "no-preference");
  await ws.open("guide");
  const first = pictures(page).first();
  await expect(first).toHaveAttribute("data-at", /\d/);
  // Nobody has asked for it, so nobody has it read out.
  await expect(says(first)).toHaveAttribute("aria-live", "off");
  await expect(button(first)).toHaveAccessibleName(/^Play again, /);
  await expect(first).toHaveAttribute("data-at", "still");
  for (const _ of ["here again", "and again"]) {
    await ws.open("agents");
    await ws.open("guide");
    await expect(button(first)).toHaveAccessibleName(/^Play, /);
    await expect(first).toHaveAttribute("data-at", "still");
  }
});

test("pictures_drawn: the first one waits until all of it can be seen", async ({
  ws,
}) => {
  const { page } = ws;
  await motion(page, "no-preference");
  await toSize(ws, 1440, 560);
  await ws.open("guide");
  const first = pictures(page).first();
  await expect(first).toBeInViewport();
  await expect(first).not.toBeInViewport({ ratio: 1 });
  // Whoever asks later hears later, so the page has looked by then.
  await first.evaluate(
    (picture) =>
      new Promise<void>((done) => {
        const observer = new IntersectionObserver(() => {
          observer.disconnect();
          requestAnimationFrame(() => done());
        });
        observer.observe(picture);
      }),
  );
  await expect(first).toHaveAttribute("data-at", "still");
  await first.evaluate((picture) => picture.scrollIntoView({ block: "end" }));
  await expect(first).toHaveAttribute("data-at", /\d/);
});

test("pictures_still: with Reduce motion nothing moves, and the steps come when they are asked for", async ({
  ws,
}) => {
  const { page } = ws;
  await motion(page, "reduce");
  // Also not the first time.
  await ws.open("guide");
  for (const picture of await pictures(page).all()) {
    await expect(picture).toHaveAttribute("data-at", "still");
    const all = await says(picture).innerText();
    const count = await countOf(picture);
    await expect(button(picture)).toHaveAccessibleName("Show the steps");
    await button(picture).focus();
    await page.keyboard.press("Enter");
    const told = new Set([all]);
    for (const at of numbered(count)) {
      await expect(picture).toHaveAttribute("data-at", at);
      told.add(await says(picture).innerText());
      expect(await page.evaluate(() => document.getAnimations().length)).toBe(
        0,
      );
      const isLast = Number(at) === count - 1;
      await expect(button(picture)).toHaveAccessibleName(
        isLast ? "Show all of it" : "Next step",
      );
      await page.keyboard.press("Enter");
    }
    // A sentence for each step, and one for the whole.
    expect(told.size).toBe(count + 1);
    await expect(picture).toHaveAttribute("data-at", "still");
    await expect(says(picture)).toHaveText(all);
  }
  // Whoever turns it on while something plays wants it now.
  const first = pictures(page).first();
  await motion(page, "no-preference");
  await expect(button(first)).toHaveAccessibleName(/^Play again, /);
  expect(await playHeld(first)).toEqual([-1]);
  await expect(first).toHaveAttribute("data-at", "0");
  await motion(page, "reduce");
  await expect(first).toHaveAttribute("data-at", "still");
});

test("pictures_still: a screen reader gets the line and the button, and the mouse nothing", async ({
  ws,
}) => {
  const page = await open(ws);
  await motion(page, "reduce");
  for (const picture of await pictures(page).all()) {
    const line = await says(picture).innerText();
    // All that there is of it, as somebody hears it.
    expect(await picture.ariaSnapshot()).toBe(
      `- button "Show the steps"\n- status: ${line}`,
    );
    await expect(says(picture)).toHaveAttribute("aria-live", "polite");
  }
  const stages = page.locator(".guide .picture-stage");
  await expect(stages).toHaveCount(9);
  for (const each of await stages.all()) {
    await each.scrollIntoViewIfNeeded();
    // What is under the mouse there is the page behind it, wherever one presses.
    const pressed = await each.evaluate((stage) => {
      const { left, top, width, height } = stage.getBoundingClientRect();
      return [0.2, 0.5, 0.8].some((x) =>
        [0.2, 0.5, 0.8].some((y) =>
          stage.contains(
            document.elementFromPoint(left + width * x, top + height * y),
          ),
        ),
      );
    });
    expect(pressed).toBe(false);
  }
  await page.locator("main h1").focus();
  await expectReachable(page);
});

// How it looks -----------------------------------------------------------------------

for (const palette of PALETTES)
  test(`guide_a11y: nothing is wrong at any size in ${PALETTE_NAMES[palette]}`, async ({
    ws,
  }) => {
    test.slow();
    const page = await open(ws);
    await motion(page, "reduce");
    await ws.call("settings.set", { key: "look.palette", value: palette });
    await expect
      .poll(() => page.evaluate(() => document.documentElement.dataset.palette))
      .toBe(palette);
    const fits = () =>
      page.evaluate(() => {
        const screen = document.querySelector(".screen");
        return screen && screen.scrollWidth <= screen.clientWidth;
      });
    for (const [width, height, size] of [
      [1280, 800, 14],
      [860, 600, 22],
      [480, 700, 14],
      [480, 700, 22],
    ] as const) {
      await ws.call("settings.set", { key: "look.size", value: size });
      await toSize(ws, width, height);
      await expect.poll(fits, `${width} with ${size}`).toBe(true);
      expect(await violations(page), `${width} with ${size}`).toEqual([]);
    }
  });

test("guide_a11y: in a small window what a picture says stays in view while it is looked at", async ({
  ws,
}) => {
  const page = await open(ws);
  await motion(page, "reduce");
  await ws.call("settings.set", { key: "look.size", value: 22 });
  await toSize(ws, 860, 600);
  const first = pictures(page).first();
  await stage(first).evaluate((stage) => stage.scrollIntoView());
  await expect(button(first)).toBeInViewport({ ratio: 1 });
  await expect(says(first)).toBeInViewport({ ratio: 1 });
  await button(first).click();
  await expect(first).toHaveAttribute("data-at", "0");
  await expect(stage(first)).toBeInViewport();
});

// What it says -----------------------------------------------------------------------
// Most of its sentences are about what other tests do: see guide/ideas.test.tsx.

test("ideas_true: a project has a branch and a folder that all its sessions use", async ({
  ws,
}) => {
  const { desk, made, main } = await onBranch(ws);
  const branch = await git(made, "branch", "--show-current");
  expect(branch).toBe("goober/gift-cards");
  const { id: other } = await ws.call("session.create", {
    project_id: desk.project,
    title: "Another question",
  });
  for (const id of [desk.session, other])
    expect((await ws.call("session.get", { id })).project_id).toBe(
      desk.project,
    );
  expect(
    (await ws.call("project.get", { id: desk.project })).workspace,
  ).toEqual(expect.objectContaining({ path: { text: made } }));

  // A change stays on that branch, and the user's own checkout is as it was.
  await git(made, "commit", "-q", "--allow-empty", "-m", "Second");
  expect(await git(main, "branch", "--show-current")).toBe("main");
  expect(await git(main, "status", "--porcelain")).toBe("");
  expect(await git(main, "log", "--format=%s")).toBe("First");
  // Both belong to one repository, so it is merged like any other.
  await git(main, "merge", "-q", branch);
  expect(await git(main, "log", "-1", "--format=%s")).toBe("Second");
});

test("ideas_true: agents only look at files, and what is said in a thread stays there", async ({
  ws,
}) => {
  const { session: session_id } = await ws.talk("Rounding", "on");
  const answer = () => ws.script([{ text: ["Half up."] }]);
  await answer();
  await ws.call("session.send_message", {
    session_id,
    text: "How do we round?",
  });
  await ws.quiet(session_id);
  const { messages } = await ws.call("message.list", { session_id });
  const { id: thread_id } = await ws.call("thread.fork", {
    session_id,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  await answer();
  await ws.call("session.send_message", {
    session_id,
    thread_id,
    text: "And what about refunds?",
  });
  await ws.quiet(session_id, thread_id);
  await answer();
  await ws.call("session.send_message", { session_id, text: "Good. Go on." });
  await ws.quiet(session_id);

  const sent = (await ws.requests()) as { tools: string[] }[];
  expect(sent).toHaveLength(3);
  for (const { tools } of sent)
    expect([...tools].sort()).toEqual([
      "list_files",
      "read_file",
      "search_files",
    ]);
  const [, thread, talk] = sent.map((each) => JSON.stringify(each));
  // The thread knows what was said until then, and nobody else knows the thread.
  expect(thread).toContain("How do we round?");
  expect(thread).toContain("And what about refunds?");
  expect(talk).toContain("Good. Go on.");
  expect(talk).not.toContain("refunds");
});
