import { SETTINGS, type SettingInfo } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import type { Known } from "./data/known.ts";
import type { Around } from "./list.tsx";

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

const { SECTIONS, SETTINGS_REGISTRY } = await import("../settings/registry.ts");
const { arrange, firstOf, rowsOf } = await import("./data/results.ts");
const { entryRow } = await import("./data/browse.ts");
const { BEGINNINGS, OWN, ownOf } = await import("./entries.ts");
const { doesOf, isPlace } = await import("./go.ts");
const { List } = await import("./list.tsx");

const KNOWN: Known = {
  sessions: new Map(),
  projects: new Map(),
  channels: new Map(),
  agents: new Map(),
};

/** What the app finds by itself, as when the engine is gone. */
const find = (text: string, assistant?: { name: string; provider: string }) =>
  arrange({
    text,
    only: undefined,
    results: assistant && { seq: 1, groups: [], rebuilding: false },
    entries: OWN,
    known: KNOWN,
    asked: assistant,
  });
const idsOf = (text: string) =>
  rowsOf(find(text)).flatMap((row) => ("id" in row ? [row.id] : []));

const access = (id: string) =>
  (SETTINGS as Record<string, SettingInfo>)[id]?.tool_access;

describe("search_settings_synonyms", () => {
  test("dark mode is Colors, and nothing comes before it", () => {
    const row = firstOf(find("dark mode"));
    expect(row).toMatchObject({ kind: "setting", id: "look.palette" });
    expect(row).toMatchObject({ known: { text: "dark mode" } });
  });

  test("each other word for a setting finds it, and so does its name", () => {
    expect(SETTINGS_REGISTRY.length).toBeGreaterThan(30);
    for (const { id, label, synonyms } of SETTINGS_REGISTRY)
      for (const word of [label, ...synonyms])
        expect(idsOf(word), `${word} for ${id}`).toContain(id);
  });

  test("the way back to the standard look is found by what is wrong", () => {
    for (const word of ["standard", "reset", "look", "can't read"])
      expect(idsOf(word), word).toContain("look.standard");
  });

  test("whoever wants to sign in comes to the keys", () => {
    for (const word of ["log in", "login", "sign in", "Sign-in"])
      expect(firstOf(find(word)), word).toMatchObject({ id: "page keys" });
  });

  test("whoever has just begun comes to what is left to do", () => {
    for (const [word, id] of [
      ["get started", "home"],
      ["getting started", "home"],
      ["first steps", "home"],
      ["set up", "home"],
      ["what is left", "home"],
      ["choose a model", "new-agent"],
      ["claude opus", "new-agent"],
      ["gpt", "new-agent"],
      ["who answers", "new-agent"],
      ["change model", "agents"],
      ["open folder", "new-project"],
      ["git", "new-project"],
      ["archived", "projects"],
      ["add a key", "page keys"],
      ["add key", "page keys"],
      ["budget", "limits.burst_ask"],
      ["cost", "limits.burst_ask"],
      ["how much", "page limits"],
      ["stop spending", "page limits"],
    ])
      expect(firstOf(find(word as string)), word).toMatchObject({ id });
  });

  test("each page of the settings is found by its name", () => {
    for (const { id, label, synonyms = [], pages = [] } of SECTIONS) {
      for (const word of [label, ...synonyms])
        expect(idsOf(word), word).toContain(`page ${id}`);
      for (const page of pages)
        expect(idsOf(page.title), page.title).toContain(`page ${page.id}`);
    }
  });
});

describe("search_flip_toggle", () => {
  test("only a switch that the engine calls small is one in the list", () => {
    for (const { id, kind } of SETTINGS_REGISTRY) {
      const own = ownOf({ key: `setting ${id}` });
      const isSmall = kind === "switch" && access(id) === "right_away";
      expect(own?.flip !== undefined, id).toBe(isSmall);
    }
    expect(ownOf({ key: "setting notify.sound" })?.flip).toBeDefined();
    expect(ownOf({ key: "setting notify.need" })?.flip).toBeUndefined();
  });

  test("everything else opens its page, at its own place", () => {
    for (const { id, kind, section } of SETTINGS_REGISTRY) {
      if (kind === "action") continue;
      const own = ownOf({ key: `setting ${id}` });
      own?.run({});
      expect(location.hash).toBe(`#/settings/${section}/${id}`);
    }
  });

  test("a control beside the list belongs to a setting that is small", () => {
    for (const { id, itself, kind } of SETTINGS_REGISTRY)
      if (itself)
        expect([kind === "action", access(id)]).toContain("right_away");
  });
});

describe("what Return does", () => {
  test("is not done for somebody who can't have read it", () => {
    const changing = OWN.map(entryRow).filter((row) => !isPlace(row));
    expect(changing.map(({ key }) => key).sort()).toEqual([
      "action search-again",
      "setting look.home_animate",
      "setting look.standard",
      "setting look.waiting_still",
      "setting notify.sound",
    ]);
  });

  test("a switch says which way it goes", () => {
    const row = rowsOf(find("play a sound")).find(({ key }) =>
      key.endsWith("notify.sound"),
    );
    if (row === undefined) throw new Error("not found");
    expect([doesOf(row, true), doesOf(row, false)]).toEqual([
      "Turn off",
      "Turn on",
    ]);
  });

  test("something new begins in the project where the user is", () => {
    const [session, project] = BEGINNINGS;
    session?.run({ project: "p1" });
    expect(location.hash).toBe("#/projects/new-session/p1");
    project?.run({ channel: "c1" });
    expect(location.hash).toBe("#/projects/new-project/c1");
  });

  test("each has a key of its own", () => {
    const keys = OWN.map(({ kind, id }) => `${kind} ${id}`);
    expect(new Set(keys).size).toBe(keys.length);
  });
});

describe("search_assistant_row", () => {
  const around: Around = {
    known: KNOWN,
    doing: new Map(),
    now: 0,
    isOn: () => false,
  };
  const draw = (
    text: string,
    assistant?: { name: string; provider: string },
  ) => {
    const listing = find(text, assistant);
    return renderToStaticMarkup(
      <List
        id="list"
        listing={listing}
        chosen={firstOf(listing)?.key}
        around={around}
        choose={() => {}}
        open={() => {}}
      />,
    );
  };
  const options = (html: string) =>
    html
      .split('role="option"')
      .slice(1)
      .map((each) => each.replace(/<[^>]*>/g, " "));

  test("it comes last, says where the words go, and is never chosen", () => {
    const assistant = { name: "Goober", provider: "Anthropic" };
    for (const text of ["dark mode", "zebra"]) {
      const html = draw(text, assistant);
      const last = options(html).at(-1);
      expect(last).toContain("Ask Goober");
      expect(last).toContain("Sends this to Anthropic");
      expect(last).toContain('aria-selected="false"');
    }
  });

  test("without anybody to ask there is no such row", () => {
    expect(draw("dark mode")).not.toMatch(/\bAsk\b|Sends this/);
  });
});
