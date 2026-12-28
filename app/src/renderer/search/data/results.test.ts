import type {
  ChatChannel,
  Project,
  SearchHit,
  SearchKind,
  SearchResults,
  Session,
} from "@goober/protocol";
import { describe, expect, test } from "vitest";
import type { AgentEntry } from "../../nav/data/workspace.ts";
import {
  arrange,
  ENGINE_KINDS,
  type Entry,
  firstOf,
  type Kind,
  type Listing,
  rowsOf,
} from "./results.ts";
import { Searchable } from "./words.ts";

const entry = (
  kind: Entry["kind"],
  id: string,
  label: string,
  synonyms: string[],
  about = "",
): Entry => ({
  kind,
  id,
  label: new Searchable(label),
  synonyms: synonyms.map((each) => new Searchable(each)),
  about: new Searchable(about),
});

const entries = [
  entry("setting", "look.palette", "Colors", ["theme", "dark mode"], "Look"),
  entry("setting", "look.size", "Interface size", ["bigger text"], "Look"),
  entry("action", "new-project", "New project", ["add a project"]),
  entry("action", "new-session", "New session", ["ask"]),
];

const hit = (id: string, change: Partial<SearchHit> = {}): SearchHit => ({
  id,
  title: null,
  excerpt: null,
  state: "open",
  channel_id: null,
  project_id: "p",
  session_id: null,
  session_title: null,
  session_first_words: null,
  thread_id: null,
  author: null,
  agent_id: null,
  created_at: 1,
  ...change,
});
const plain = (text: string) => ({ text, marks: [] });
const titled = (id: string, title: string) => hit(id, { title: plain(title) });
const said = (id: string, text: string, change: Partial<SearchHit> = {}) =>
  hit(id, { excerpt: plain(text), author: "user", session_id: "s", ...change });

const results = (
  groups: Partial<Record<SearchKind, SearchHit[]>>,
  totals: Partial<Record<SearchKind, number>> = {},
): SearchResults => ({
  seq: 1,
  rebuilding: false,
  groups: Object.entries(groups).map(([name, hits]) => {
    const kind = name as SearchKind;
    return { kind, hits, total: totals[kind] ?? hits.length };
  }),
});

const session = (id: string, words: string | null, created_at: number) =>
  ({
    id,
    title: null,
    first_words: words,
    state: "open",
    created_at,
  }) as Session;

const byId = <T extends { id: string }>(all: readonly T[]) =>
  new Map(all.map((it) => [it.id, it]));

type Asks = Partial<Parameters<typeof arrange>[0]>;

const list = (
  text: string,
  {
    sessions = [],
    projects = [],
    channels = [],
    agents = [],
    ...change
  }: Asks & {
    sessions?: Session[];
    projects?: Project[];
    channels?: ChatChannel[];
    agents?: AgentEntry[];
  } = {},
): Listing =>
  arrange({
    text,
    only: undefined,
    results: results({}),
    entries,
    known: {
      sessions: byId(sessions),
      projects: byId(projects),
      channels: byId(channels),
      agents: byId(agents),
    },
    ...change,
  });

/** Each group as its name and the keys of its rows. */
const keys = ({ groups }: Listing) =>
  groups.map(({ id, rows }) => [id, ...rows.map(({ key }) => key)]);

describe("search_results_grouping", () => {
  test("first the best one, then a few of each kind", () => {
    const found = results(
      {
        message: ["m1", "m2", "m3", "m4", "m5"].map((id) => said(id, "pay")),
        project: [titled("p1", "Shop"), titled("p2", "Payments")],
        session: [titled("s1", "Pay later"), titled("s2", "Fix the pay page")],
      },
      { message: 214 },
    );
    const listing = list("pay", { results: found });
    expect(keys(listing)).toEqual([
      // The shortest name that begins like this.
      ["best", "project p2"],
      ["session", "session s1", "session s2"],
      ["project", "project p1"],
      [
        "message",
        ...["m1", "m2", "m3", "m4"].map((id) => `message ${id}`),
        "more message",
      ],
    ]);
    expect(listing.total).toBe(218);
    expect(firstOf(listing)?.key).toBe("project p2");
    expect(list("pay", { results: found })).toEqual(listing);
  });

  test("a name that somebody is typing stays on top until it is complete", () => {
    const found = results({
      session: [
        titled("s1", "New onboarding project"),
        titled("s2", "New project page"),
      ],
    });
    for (const typed of ["new p", "new pro", "new project"])
      expect(firstOf(list(typed, { results: found }))?.key, typed).toBe(
        "action new-project",
      );
  });

  test("a plan stands with what the user named, before what was said", () => {
    const found = results({
      plan_document: [
        hit("d1", { title: plain("Pay page"), session_id: "s1" }),
        hit("d2", { title: plain("Rollout"), excerpt: plain("They pay.") }),
      ],
      session: [titled("s1", "Pay page")],
      message: [said("m1", "pay")],
    });
    // One with the title that was typed is no better than its session.
    expect(keys(list("pay", { results: found }))).toEqual([
      ["best", "session s1"],
      ["plan_document", "plan_document d1", "plan_document d2"],
      ["message", "message m1"],
    ]);
    const only: Kind = "plan_document";
    expect(keys(list("pay", { results: found, only }))).toEqual([
      ["plan_document", "plan_document d1", "plan_document d2"],
    ]);
    // The engine leaves out what nobody asks for.
    expect(ENGINE_KINDS).toContain("plan_document");
  });

  test("the order inside of a kind is the one of the engine", () => {
    const found = results({
      message: [said("m2", "b"), said("m9", "b"), said("m1", "b")],
    });
    const listing = list("word", { results: found });
    expect(rowsOf(listing).map(({ key }) => key)).toEqual([
      "message m2",
      "message m9",
      "message m1",
    ]);
  });

  test("while there is only one kind there is room for more of it", () => {
    const many = Array.from({ length: 12 }, (_, at) => said(`m${at}`, "b"));
    const [, group] = list("word", {
      results: results({ message: many }, { message: 12 }),
    }).groups;
    expect(group?.rows).toHaveLength(11);
    expect(group?.rows.at(-1)).toMatchObject({ kind: "more", total: 12 });
  });

  test("the best one is not announced again as one of more", () => {
    const five = Array.from({ length: 5 }, (_, at) => titled(`s${at}`, "Pay"));
    const found = results({ session: five, project: [titled("p", "x")] });
    const [, sessions] = list("pay", { results: found }).groups;
    expect(sessions?.rows).toHaveLength(4);
    expect(sessions?.rows.at(-1)?.kind).toBe("session");
  });

  test("a list of one kind has all of it, without a best one", () => {
    const many = Array.from({ length: 50 }, (_, at) => said(`m${at}`, "b"));
    const found = results({ message: many }, { message: 900 });
    const listing = list("word", { results: found, only: "message" });
    expect(listing.groups.map(({ id, rows }) => [id, rows.length])).toEqual([
      ["message", 50],
    ]);
    expect(listing.total).toBe(900);
    const only: Kind = "setting";
    expect(keys(list("size", { results: found, only }))).toEqual([
      ["setting", "setting look.size"],
    ]);
  });
});

describe("settings and actions", () => {
  test("are found by any of their words, and say by which", () => {
    const [row] = rowsOf(list("dark mode"));
    expect(row).toMatchObject({
      key: "setting look.palette",
      known: { text: "dark mode" },
    });
    expect(rowsOf(list("colo"))[0]).not.toHaveProperty("known.text");
    expect(firstOf(list("text bigger"))?.key).toBe("setting look.size");
    // One word from here and one from there.
    expect(firstOf(list("size look"))?.key).toBe("setting look.size");
  });

  test("another word for one gives way to something with that name", () => {
    const found = results({ session: [titled("s", "Dark corners")] });
    expect(firstOf(list("dark", { results: found }))?.key).toBe("session s");
    expect(firstOf(list("theme", { results: found }))?.key).toBe(
      "setting look.palette",
    );
  });
});

describe("two that begin the same", () => {
  const own = [
    entry("action", "new-session", "New session", []),
    entry("action", "new-agent", "New agent", []),
    entry("action", "new", "New", []),
  ];

  test("stay in the order of the app, until one is complete", () => {
    const ids = (text: string, entries: Entry[]) =>
      rowsOf(list(text, { entries })).map(({ key }) => key);
    expect(ids("ne", own)).toEqual([
      "action new-session",
      "action new-agent",
      "action new",
    ]);
    expect(ids("new", own)[0]).toBe("action new");
    expect(ids("new a", own)).toEqual(["action new-agent"]);
  });
});

describe("two that are called the same", () => {
  const limits = [
    entry("setting", "coding.most", "Warn me above this many", ["limit"]),
    entry("setting", "notify.limit", "A spending limit is reached", []),
    entry("setting", "notify.day", "The limit", []),
    {
      ...entry("setting", "page limits", "All spending limits", []),
      isPage: true,
    },
    entry("setting", "limits.day", "Stop for the day", [], "Spending limits"),
  ];

  test("the name counts more than another word for it", () => {
    const listing = list("limit", { entries: limits });
    expect(rowsOf(listing).map(({ key }) => key)).toEqual([
      // The page that has them, and then as they stand in the settings.
      "setting page limits",
      "setting notify.limit",
      "setting notify.day",
      "setting coding.most",
      "setting limits.day",
    ]);
  });

  test("each says why it is there", () => {
    const rows = rowsOf(list("limit", { entries: limits }));
    const marks = rows.map((row) =>
      row.kind === "setting"
        ? [row.name, row.known, row.about].map((it) => it?.marks.length ?? 0)
        : [],
    );
    expect(marks).toEqual([
      [1, 0, 0],
      [1, 0, 0],
      [1, 0, 0],
      [0, 1, 0],
      [0, 0, 1],
    ]);
  });
});

describe("search_local_only", () => {
  const name = (text: string) => ({ name: { text } });
  const things = {
    sessions: [
      { ...session("s1", null, 1), title: { text: "Web shop" } },
      { ...session("s2", null, 2), title: { text: "Our web shop" } },
      session("s3", "Is the web shop down?", 3),
      { ...session("s4", null, 4), title: "purged" },
    ] as Session[],
    projects: [{ id: "p", state: "open", ...name("shop") }] as Project[],
    channels: [{ id: "c", archived: true, ...name("Shops") }] as ChatChannel[],
    agents: [
      {
        id: "a",
        archived: false,
        ...name("Margo"),
        handle: { text: "shopper" },
      },
    ] as AgentEntry[],
  };

  test("everything with a name is found without the engine", () => {
    const alone = { ...things, results: undefined };
    expect(keys(list("web shop", alone))).toEqual([
      ["best", "session s1"],
      ["session", "session s3", "session s2"],
    ]);
    const listing = list("shop", alone);
    expect(keys(listing)).toEqual([
      ["best", "project p"],
      ["channel", "channel c"],
      ["agent", "agent a"],
      ["session", "session s3", "session s2", "session s1"],
    ]);
    expect(listing.total).toBe(6);
    expect(rowsOf(listing)[1]).toMatchObject({ hit: { state: "archived" } });
  });

  test("with the engine they don't come twice", () => {
    const found = results({ session: [titled("s1", "Web shop")] });
    expect(keys(list("web shop", { ...things, results: found }))).toEqual([
      ["best", "session s1"],
      ["session", "session s3"],
    ]);
  });
});

describe("sessions without a title", () => {
  const sessions = [
    session("old", "Why is the cart slow?", 1),
    session("new", "Cart slow again\u2026", 3),
    session("none", null, 4),
  ];

  test("are found by how they began, the newest first", () => {
    const listing = list("cart slow", {
      sessions,
      results: results({ session: [titled("t", "Is the cart slow")] }),
    });
    expect(keys(listing)).toEqual([
      ["best", "session new"],
      ["session", "session t", "session old"],
    ]);
    expect(rowsOf(listing)[0]).toMatchObject({
      name: { text: "Cart slow again\u2026", marks: [{ start: 0 }, {}] },
    });
  });

  test("don't come a second time as their first message", () => {
    const first = said("m1", "Cart slow again, and the page too", {
      session_id: "new",
      session_first_words: "Cart slow again\u2026",
    });
    const reply = { ...first, id: "m2", author: "agent" };
    const other = { ...first, id: "m3", excerpt: plain("the cart is slow") };
    const found = results({ message: [first, reply, other] }, { message: 30 });
    const listing = list("cart slow", { sessions, results: found });
    expect(rowsOf(listing).map(({ key }) => key)).toEqual([
      "session new",
      "session old",
      "message m2",
      "message m3",
      "more message",
    ]);
    expect(listing.total).toBe(31);
    // With the messages alone there is nothing else that says it.
    const only = list("cart slow", {
      sessions,
      results: found,
      only: "message",
    });
    expect(only.total).toBe(30);
  });
});

describe("when there is nothing", () => {
  test("a session about it is offered, and Return does not begin one", () => {
    const listing = list(" quokka? ");
    expect(rowsOf(listing)).toEqual([
      { key: "start", kind: "start", text: "quokka?" },
    ]);
    expect(listing.total).toBe(0);
    expect(firstOf(listing)).toBeUndefined();
  });

  test("it isn't offered before everything was looked through", () => {
    expect(rowsOf(list("quokka", { results: undefined }))).toEqual([]);
    expect(rowsOf(list("quokka", { only: "message" }))).toEqual([]);
  });

  test("the files of the project are the next place to look", () => {
    const inside = { project: { id: "p" } as Project, session: "s" };
    const keysOf = (text: string, more: Parameters<typeof list>[1] = {}) =>
      rowsOf(list(text, { inside, ...more })).map(({ key }) => key);
    const nothing = list("quokka", { inside });
    expect(keysOf("quokka")).toEqual(["inside", "start"]);
    expect(firstOf(nothing)?.key).toBe("inside");
    // Only what is found is counted.
    expect(nothing.total).toBe(0);
    expect(keysOf("quokka", { only: "file" })).toEqual(["inside"]);
    expect(keysOf("quokka", { only: "message" })).toEqual([]);
    // Until then it would be chosen, and stay that when something is found.
    expect(keysOf("quokka", { results: undefined })).toEqual([]);
    const found = list("theme", { inside });
    expect(rowsOf(found).at(-1)?.key).toBe("inside");
    expect(firstOf(found)?.key).not.toBe("inside");
  });

  test("words that nobody can look for find nothing", () => {
    expect(list("?!")).toEqual({ groups: [], total: 0 });
  });
});

describe("when a finger slipped", () => {
  test("what was meant is there, and says that it is a guess", () => {
    const listing = list("new sesion");
    expect(listing.groups.map(({ label }) => label)).toEqual([
      "Did you mean",
      undefined,
    ]);
    expect(keys(listing)).toEqual([
      ["meant", "action new-session"],
      ["rest", "start"],
    ]);
    expect(listing.total).toBe(1);
    expect(firstOf(listing)).toMatchObject({
      id: "new-session",
      name: {
        marks: [
          { start: 0, end: 3 },
          { start: 4, end: 11 },
        ],
      },
    });
    expect(rowsOf(list("theem"))[0]).toMatchObject({
      id: "look.palette",
      known: { text: "theme", marks: [{ start: 0, end: 5 }] },
    });
  });

  test("nobody is corrected who found something, or who is not done", () => {
    const found = results({ session: [titled("s", "New sesion")] });
    expect(keys(list("new sesion", { results: found }))).toEqual([
      ["best", "session s"],
    ]);
    expect(rowsOf(list("new sesion", { results: undefined }))).toEqual([]);
    expect(rowsOf(list("new sesion", { only: "message" }))).toEqual([]);
  });

  test("among the settings alone it works without the engine, too", () => {
    const only = { only: "setting", results: undefined } as const;
    expect(keys(list("theem", only))).toEqual([
      ["meant", "setting look.palette"],
    ]);
    expect(rowsOf(list("new sesion", only))).toEqual([]);
  });
});

describe("search_assistant_row", () => {
  const asked = { name: "Pip", provider: "Anthropic" };

  test("comes last, and Return never means it", () => {
    for (const text of ["colors", "quokka"]) {
      const listing = list(text, { asked });
      expect(rowsOf(listing).at(-1)).toEqual({
        key: "assistant",
        kind: "assistant",
        asked,
      });
      expect(firstOf(listing)?.kind).not.toBe("assistant");
    }
    expect(firstOf(list("quokka", { asked }))).toBeUndefined();
  });

  test("is not there while there is nobody to ask", () => {
    for (const text of ["colors", "quokka"])
      expect(JSON.stringify(list(text))).not.toContain("assistant");
  });
});
