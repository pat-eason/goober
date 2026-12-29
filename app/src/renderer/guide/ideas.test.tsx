// The ideas themselves: that each is told, that it is short, that its way leads to a
// place that there is, and that the words of the app in it are those that the app has.

import type { CodingRunState } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";

const location = { hash: "" };
vi.stubGlobal("location", location);
vi.stubGlobal("localStorage", { getItem: () => null, setItem() {} });
vi.stubGlobal("document", { querySelector: () => null, addEventListener() {} });
vi.stubGlobal("window", {
  location,
  addEventListener() {},
  goober: {
    onStatus() {},
    onMenu() {},
    invoke: async () => ({ error: { code: "not_connected", message: "" } }),
    subscribe: () => () => {},
    lastLook: () => null,
  },
});

const { CHAPTERS } = await import("./chapters.ts");
const example = await import("./example.ts");
const { guideAt, IDEAS, ideaAt, MOST_TO_KNOW } = await import("./ideas.ts");
const { SECTIONS } = await import("../settings/registry.ts");
const { parseRoute } = await import("../shell/routes.ts");
const { RUNNABLE, TOOL_NAMES } = await import("../tools/names.ts");
const { pageTitle, start } = await import("../handoff/words.ts");
const { inShort } = await import("../inbox/words.ts");
const { placeOf } = await import("../nav/places.ts");
const { runWords } = await import("../running/words.ts");

/** Everything that somebody reads about an idea, without its way. */
const textOf = ({ says, example, know }: (typeof IDEAS)[number]) =>
  [says, example, ...know].join(" ");
const all = IDEAS.map(textOf).join(" ");

describe("ideas_page", () => {
  test("every idea is on the page once, in its order", () => {
    expect(CHAPTERS.flatMap(({ ideas }) => ideas)).toEqual(
      IDEAS.map(({ id }) => id),
    );
    expect(IDEAS.map(({ id }) => id)).toEqual([
      "change",
      "channel",
      "project",
      "session",
      "checkout",
      "agents",
      "coding-tools",
      "plan",
      "threads",
      "waiting",
      "at-and-slash",
    ]);
  });

  test.each(IDEAS.map((idea) => [idea.name, idea] as const))(
    "%s: a sentence, the example, a few lines and a way",
    (_, idea) => {
      const { id, name, asks, says, example, know, place } = idea;
      expect(ideaAt(id)).toBe(idea);
      for (const text of [name, asks, says, example, ...know, place.label])
        expect(text.trim(), id).toBe(text);
      // One sentence. A name of a file has a dot in it as well.
      expect(says.match(/[.?!](\s|$)/g), says).toHaveLength(1);
      expect(says.endsWith(".")).toBe(true);
      expect(asks.endsWith("?")).toBe(true);
      expect(know.length).toBeGreaterThan(0);
      expect(know.length).toBeLessThanOrEqual(MOST_TO_KNOW);
      for (const line of [says, ...know])
        expect(line.length, line).toBeLessThanOrEqual(110);
      // What is code has a beginning and an end.
      for (const text of [says, example, ...know])
        expect(text.split("`").length % 2, text).toBe(1);
      expect(place.label.length).toBeGreaterThan(0);
    },
  );

  test("the way of an idea leads to a screen, and to nothing that does something", () => {
    const { home, everything, agents, tools } = placeOf;
    const allowed = new Set([
      home,
      everything,
      agents,
      tools,
      placeOf.newProject(),
      placeOf.newSession(),
      "#/settings/workspaces",
    ]);
    for (const { id, place } of IDEAS)
      expect(allowed.has(place.href), `${id}: ${place.href}`).toBe(true);
    for (const { place } of IDEAS) {
      const { screen, rest } = parseRoute(place.href);
      if (screen === "settings")
        expect(SECTIONS.map(({ id }) => id)).toContain(rest[0]);
    }
  });

  test("an address that no idea has is the whole page", () => {
    for (const id of [undefined, "", "assistant", "__proto__", "Channel"])
      expect(ideaAt(id)).toBeUndefined();
    expect(guideAt()).toBe("#/guide");
    expect(guideAt("channel")).toBe("#/guide/channel");
  });
});

// That each sentence is so: see proof.test.ts.
describe("ideas_true", () => {
  test("a name of the app in a sentence is the one that the app uses", () => {
    expect(inShort({ waiting: 1, toSee: 1 })).toEqual({
      waiting: "1 waiting",
      toSee: "1 to look at",
    });
    expect(all).toContain("“Waiting”");
    expect(all).toContain("“To look at”");
  });

  test("a picture has the words that the user finds in the app", () => {
    const drawn = CHAPTERS.map((chapter) => {
      const What = "picture" in chapter ? chapter.picture.Draw : chapter.still;
      return renderToStaticMarkup(<What at={undefined} />);
    });
    const { TOOL } = example;
    const tool = RUNNABLE[0] as string;
    const now = (state: CodingRunState) =>
      runWords({ state, changed_at: 0 }, undefined, 0);
    const said: [idea: (typeof IDEAS)[number]["id"], words: string][] = [
      ["change", pageTitle(tool)],
      ["change", start(tool)],
      ["waiting", inShort({ waiting: 1, toSee: 0 }).waiting as string],
      ["waiting", now("working")],
      ["waiting", now("needs_you")],
    ];
    expect(pageTitle(tool)).toContain(TOOL);
    for (const [idea, words] of said) {
      const at = CHAPTERS.findIndex(({ ideas }) => ideas.includes(idea));
      expect(drawn[at], `${idea}: ${words}`).toContain(words);
    }
  });

  test("nothing is told that isn't there yet", () => {
    expect(all).not.toMatch(/\bassistant\b|\bMCP\b|\bplugins?\b|\bsoon\b/i);
  });

  test("the example is one story, and its sum is right", () => {
    const { AFTER, BEFORE, BRANCH, DONE_WHEN, FOLDER, PROJECT, TEST } = example;
    const slug = PROJECT.name.toLowerCase().replaceAll(" ", "-");
    expect(BRANCH).toBe(`goober/${slug}`);
    expect(FOLDER.endsWith(`/${example.REPOSITORY}/${slug}`)).toBe(true);
    const lines = [5.49, 5.49, 5.49].map((price) => price * 0.85);
    const round = (sum: number) => (Math.round(sum * 100) / 100).toFixed(2);
    const sum = (all: number[]) => all.reduce((a, b) => a + b, 0);
    expect(round(sum(lines))).toBe("14.00");
    expect(round(sum(lines.map((line) => Number(round(line)))))).toBe("14.01");
    expect(DONE_WHEN).toBe("3 at 5.49 with 15% off cost 14.00");
    expect(TEST).toContain("14.00");
    expect([BEFORE, AFTER]).toEqual([
      "sum(lines.map(round))",
      "round(sum(lines))",
    ]);
  });

  test("a coding tool is called as everywhere else", () => {
    expect(Object.values(TOOL_NAMES)).toContain(example.TOOL);
    expect(Object.values(TOOL_NAMES)).toContain(example.OTHER_TOOL);
    expect(example.TOOL).not.toBe(example.OTHER_TOOL);
  });
});
