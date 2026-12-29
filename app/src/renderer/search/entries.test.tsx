import {
  type Project,
  SETTINGS,
  type SearchHit,
  type Session,
  type SettingInfo,
} from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { TOOL_NAMES } from "../tools/names.ts";
import type { RepositoryEntry } from "../workspaces/data.ts";
import type { Known } from "./data/known.ts";
import type { Entry, Listing } from "./data/results.ts";
import type { Own } from "./entries.ts";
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

const { IDEAS } = await import("../guide/ideas.ts");
const { SECTIONS, SETTINGS_REGISTRY } = await import("../settings/registry.ts");
const { arrange, firstOf, rowsOf } = await import("./data/results.ts");
const { browse, entryRow } = await import("./data/browse.ts");
const { BEGINNINGS, EVERYTHING_THAT_RUNS, OWN, ownOf } = await import(
  "./entries.ts"
);
const { doesOf, isPlace } = await import("./go.ts");
const { List } = await import("./list.tsx");
const { workEntries } = await import("./work.ts");
const { Searchable } = await import("./data/words.ts");

const KNOWN: Known = {
  sessions: new Map(),
  projects: new Map(),
  channels: new Map(),
  agents: new Map(),
};

const SESSION = {
  id: "s1",
  project_id: "p1",
  state: "open",
  title: { text: "Waits", needs_marking: false },
} as unknown as Session;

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

  test("ideas_found: whoever needs help comes to how it works, and to the very idea", () => {
    for (const [word, id] of [
      ["help", "guide"],
      ["how", "guide"],
      ["guide", "guide"],
      ["how goober works", "guide"],
    ])
      expect(firstOf(find(word as string)), word).toMatchObject({ id });
    for (const { id, name, asks, words } of IDEAS) {
      // What somebody asks is about nothing else.
      expect(firstOf(find(asks)), asks).toMatchObject({ id: `guide-${id}` });
      // A name can be that of a place too, which was there first.
      for (const word of [name, ...words])
        expect(idsOf(word), word).toContain(`guide-${id}`);
      ownOf({ key: `action guide-${id}` })?.run({});
      expect(location.hash).toBe(`#/guide/${id}`);
    }
    ownOf({ key: "action guide" })?.run({});
    expect(location.hash).toBe("#/guide");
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

describe("search_actions", () => {
  const project = (id: string, name: string, change = {}): Project =>
    ({
      id,
      name: { text: name },
      state: "open",
      workspace: { state: "ready", branch: { text: `goober/${id}` } },
      ...change,
    }) as Project;
  const work = (projects: Project[], here?: string, used: string[] = []) =>
    workEntries({
      projects,
      repositories: [
        { id: "r1", name: { text: "shop" }, removed: false },
        { id: "r2", name: { text: "old" }, removed: true },
      ] as RepositoryEntry[],
      tools: ["claude"],
      here,
      used,
    });
  const names = (text: string, entries: Own[]) =>
    rowsOf(
      arrange({
        text,
        only: undefined,
        results: undefined,
        entries: [...OWN, ...entries],
        known: KNOWN,
      }),
    ).flatMap((row) =>
      row.kind === "action" || row.kind === "setting" ? [row.name.text] : [],
    );
  const [start, terminal] = [
    `Start ${TOOL_NAMES.claude} in`,
    "New terminal in",
  ];

  test("each project has its own, and each repository a new project", () => {
    const all = work([project("p1", "Gift cards"), project("p2", "Taxes")]);
    expect(names("gift", all)).toEqual([
      `${start} Gift cards`,
      `${terminal} Gift cards`,
    ]);
    expect(names("claude tax", all)).toEqual([`${start} Taxes`]);
    expect(names("new project shop", all)).toEqual(["New project in shop"]);
    // What the app has itself comes first.
    expect(names("new", all).slice(0, 2)).toEqual([
      "New session",
      "New project",
    ]);
  });

  test("only where something can start", () => {
    const at = (state: string) => ({ workspace: { state, branch: null } });
    const all = work([
      project("p1", "One", { state: "closed" }),
      project("p2", "Two", at("missing")),
      project("p3", "Three", at("trashed")),
      project("p4", "Four", at("creating")),
      project("p5", "Five", at("folder")),
    ]);
    const [five, , four] = all;
    expect(all.map(({ label }) => label.text)).toEqual([
      `${start} Four`,
      `${terminal} Four`,
      `${start} Five`,
      `${terminal} Five`,
      "New project in shop",
    ]);
    expect(five?.about.text).toBe("In its folder.");
    expect(four?.about.text).toBe("In its folder.");
  });

  test("where the user is comes first, and then what was used last", () => {
    const all = ["a", "b", "c", "d"].map((id) => project(id, id.repeat(3)));
    const order = work(all, "c", ["d", "c", "d"]).map(({ label }) =>
      label.text.replace(/^.* /, ""),
    );
    expect(new Set(order)).toEqual(
      new Set(["ccc", "ddd", "aaa", "bbb", "shop"]),
    );
    expect(order.slice(0, 2)).toEqual(["ccc", "ccc"]);
  });

  test("what a project is called changes nothing about the settings", () => {
    const all = work([project("p1", "Dark mode")]);
    expect(names("dark mode", all)[0]).toBe("Colors");
  });

  test("whoever types only the name of a project wants the project", () => {
    const said = { id: "m1", title: null, excerpt: null } as SearchHit;
    const best = (text: string) =>
      firstOf(
        arrange({
          text,
          only: undefined,
          results: {
            groups: [{ kind: "message", hits: [said], total: 1 }],
            rebuilding: false,
            seq: 1,
          },
          entries: work([project("p1", "Gift cards")]),
          known: KNOWN,
        }),
      )?.kind;
    // What was said about it comes before what can be begun in it.
    expect(best("gift")).toBe("message");
    expect(best("start gift")).toBe("action");
  });

  test("a row that starts something waits to be read", () => {
    const [tool, shell, repository] = work([project("p1", "Gift cards")]);
    expect([tool, shell, repository].map((own) => own?.changes)).toEqual([
      true,
      true,
      undefined,
    ]);
    expect(tool?.does).toBe(`Start ${TOOL_NAMES.claude}`);
    repository?.run({});
    expect(location.hash).toBe("#/projects/new-project-in/r1");
  });
});

describe("search_running", () => {
  const entry = (
    id: string,
    label: string,
    tool: string,
    project: string,
  ): Entry => ({
    id: `coding_run:${id}`,
    kind: "running",
    label: new Searchable(label),
    synonyms: label === tool ? [] : [new Searchable(tool)],
    about: new Searchable(`${tool} in ${project}`),
    of: new Searchable(project),
  });
  const running = [
    entry("1", "Retry with backoff", TOOL_NAMES.claude, "Webhooks"),
    entry("2", TOOL_NAMES.claude, TOOL_NAMES.claude, "Fees"),
    entry("3", "New limits", TOOL_NAMES.codex, "Limits"),
  ];
  const groups = (text: string) =>
    arrange({
      text,
      only: undefined,
      results: undefined,
      entries: [...OWN, ...running],
      known: KNOWN,
    }).groups;
  const first = (text: string) => groups(text)[0]?.rows[0]?.key;

  test("by what it works on, and by the name of its tool", () => {
    expect(first("retry back")).toBe("running coding_run:1");
    const found = groups(TOOL_NAMES.claude).flatMap(({ rows }) => rows);
    expect(found.map(({ key }) => key)).toEqual(
      expect.arrayContaining(["running coding_run:1", "running coding_run:2"]),
    );
  });

  test("a setting keeps its place, whatever a tool says that it works on", () => {
    expect(first("dark mode")).toBe("setting look.palette");
  });

  test("its project finds it too, after everything that is called so", () => {
    const project = {
      ...entry("4", "Webhooks", "Terminal", ""),
      of: undefined,
    };
    const { groups } = arrange({
      text: "webhooks",
      only: undefined,
      results: undefined,
      entries: [...running, project as Entry],
      known: KNOWN,
    });
    expect(groups.map(({ label, rows }) => [label, rows[0]?.key])).toEqual([
      ["Best match", "running coding_run:4"],
      ["Running", "running coding_run:1"],
    ]);
  });

  test("before anything is typed: after the last sessions, and not all of many", () => {
    const shown = (running: readonly Entry[]) =>
      browse({
        only: undefined,
        recent: ["s1"],
        here: undefined,
        running,
        everythingThatRuns: EVERYTHING_THAT_RUNS,
        beginnings: BEGINNINGS,
        entries: [...OWN, ...running],
        known: { ...KNOWN, sessions: new Map([["s1", SESSION]]) },
      });
    const labels = ({ groups }: Listing) => groups.map(({ label }) => label);
    const some = shown(running);
    expect(labels(some)).toEqual(["Recent sessions", "Running", "Actions"]);
    // Return goes back to where one was, as it does while nothing runs.
    expect(firstOf(some)?.key).toBe("session s1");
    expect(some.groups[1]?.rows.map(({ key }) => key)).toEqual(
      running.map(({ id }) => `running ${id}`),
    );
    expect(labels(shown([]))).toEqual(["Recent sessions", "Actions"]);

    const many = "abcdefg".split("").map((id) => entry(id, id, id, id));
    const rows = shown(many).groups[1]?.rows ?? [];
    expect(rows).toHaveLength(6);
    expect(rows.at(-1)?.key).toBe("action terminals");
  });

  test("one that has stopped meanwhile leads nowhere", () => {
    expect(ownOf({ key: "running coding_run:1" })).toBeUndefined();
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
