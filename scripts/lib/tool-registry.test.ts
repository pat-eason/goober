import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { TOOL_NAMES } from "../../app/src/renderer/tools/names.ts";
import {
  checkRegistry,
  GROUPS,
  ONLY_THE_APP,
  REASONS,
  readTables,
  STILL_OPEN,
} from "./tool-registry.ts";

const registry = new URL("../../tools/registry/", import.meta.url);
const committed = (name: string): string =>
  readFileSync(new URL(name, registry), "utf8");

type Fields = Record<string, string>;
const NOBODY =
  "{ assistant = false, mcp_look = false, mcp_change = false }" as const;

/** A class 3 entry that nothing is wrong with, but for what `other` changes. */
function problemsOf(other: Fields): string[] {
  const fields: Fields = {
    method: '"limits.set"',
    class: "3",
    group: '"go"',
    exposure: NOBODY,
    does: '"Changes a limit."',
    screen: '"settings/limits"',
    field: '"limits.daily_stop"',
    reason: '"spend_lever"',
    withheld: '"It is for the user."',
    ...other,
  };
  const lines = Object.entries(fields).map(
    ([key, value]) => `${key} = ${value}`,
  );
  const text = `[[entry]]\n${lines.join("\n")}\n`;
  return checkRegistry(new Map([["U1.toml", text]]), ["limits.set"]).problems;
}

describe("registry_classes_closed", () => {
  test("three classes, nine groups and seven reasons", () => {
    expect([GROUPS.length, REASONS.length]).toEqual([9, 7]);
    for (const reason of REASONS)
      expect(problemsOf({ reason: `"${reason}"` })).toEqual([]);
    for (const reason of ['"other"', '""', "3", "true"])
      expect(problemsOf({ reason }).join()).toContain("reason has to be");
    for (const its of ["0", "4", '"3"', "true"])
      expect(problemsOf({ class: its }).join()).toContain("class has to be");
    for (const group of ['"other"', '"Go"', "1"])
      expect(problemsOf({ group }).join()).toContain("group has to be");
  });

  test("what is for the user only stays in class 3", () => {
    for (const method of [
      "secrets.exists",
      "limits.get",
      "price.set",
      "burst.continue",
      "repository.remove",
      "links.allow_site",
      "litellm.get",
      "litellm.set",
      "litellm.set_models",
      "litellm.remove",
      "mcp.remove",
      "terminal.input",
      "assistant.approve",
      "assistant.set_tier",
      "message.purge",
      "agent.purge_persona",
      "workspace.forget",
    ]) {
      const problems = problemsOf({ method: `"${method}"`, class: "2" }).join();
      expect(problems, method).toContain(`${method} is for the user only`);
    }
    const problems = problemsOf({ method: '"price.get"', class: "2" }).join();
    expect(problems).not.toContain("user only");
  });

  test("schema.md has all of them", () => {
    const schema = committed("schema.md");
    for (const name of [...GROUPS, ...REASONS])
      expect(schema).toContain(`| \`${name}\` |`);
  });
});

test("a text is right for any coding tool", () => {
  // "pi" is in too many words.
  const names = Object.values(TOOL_NAMES).filter((name) => name.length > 2);
  expect(names.length).toBeGreaterThan(2);
  for (const name of [...names, "Claude"])
    for (const field of ["does", "note", "withheld"])
      expect(problemsOf({ [field]: `"It starts ${name}."` }).join()).toContain(
        `${field} has ${name}, and it has to be right for any coding tool`,
      );
  expect(problemsOf({ note: '"It is for Claude Opus."' })).toEqual([]);
});

test("only what the files use is read", () => {
  const read = (text: string) => {
    const problems: string[] = [];
    const tables = readTables(text, (line, what) =>
      problems.push(`${line}: ${what}`),
    );
    return { problems, values: tables.map(({ values }) => [...values]) };
  };
  expect(
    read('# x\n\n[[entry]]\na = "b # c"\nd = 1\ne = true\nf = { g = true }\n'),
  ).toEqual({
    problems: [],
    values: [
      [
        ["a", "b # c"],
        ["d", 1],
        ["e", true],
        ["f", { g: true }],
      ],
    ],
  });
  for (const line of [
    "a = 'b'",
    'a = """b"""',
    'a = "\\u0041"',
    'a = "b" # c',
    "a = [1]",
    "a = -1",
    "a = 1.5",
    "a = { b = 1 }",
    "a = { b = true, b = false }",
    'a.b = "c"',
    '"a" = "c"',
    "a",
    "[entry]",
    "[[entry.part]]",
  ])
    expect(read(`[[entry]]\n${line}`).problems, line).toHaveLength(1);
  expect(read('a = "b"').problems).toEqual(["1: a is in no entry"]);
  expect(read("[[entry]]\na = 1\na = 2").problems).toEqual([
    "3: a is there twice",
  ]);
});

test("the backlog is what may still be open, and no more", () => {
  const open = readTables(committed("BACKLOG.toml"), () => {});
  const methods = open.map(({ values }) => values.get("method"));
  expect(methods.sort()).toEqual([...STILL_OPEN]);
});

test("nobody but the assistant can ask to move a task, and never undo it", () => {
  // What is in a plan decides what a build is given.
  const entries = readTables(committed("U74.toml"), () => {});
  const move = entries.find(
    ({ values }) => values.get("method") === "tasks.move",
  );
  expect(move?.values.get("class")).toBe(2);
  expect(move?.values.get("exposure")).toEqual({
    assistant: true,
    mcp_look: false,
    mcp_change: false,
  });
  expect(move?.values.get("withheld")).toMatch(/outside tool cannot/);
  expect(move?.values.has("undo")).toBe(false);
  expect(move?.values.get("does_not")).toContain("confirm it again");
});

test("what a tool may do with the tabs of a session", () => {
  const tables = readTables(committed("U68.toml"), () => {});
  const nobody = { assistant: false, mcp_look: false, mcp_change: false };
  const assistant = { ...nobody, assistant: true };
  const entries = tables
    .filter(({ name }) => name === "entry")
    .map(({ values }) => Object.fromEntries(values));
  const reads = { class: 1, reads: true, exposure: assistant };
  expect(entries).toMatchObject([
    { method: "terminal.rename", class: 1, undo: "terminal.rename" },
    { method: "work_layout.elsewhere", ...reads },
    { method: "work_layout.find", ...reads },
    { method: "work_layout.get", ...reads },
    { method: "work_layout.last", ...reads },
    { method: "work_layout.marks", ...reads },
    {
      method: "work_layout.set",
      class: 1,
      undo: "work_layout.set",
      exposure: assistant,
    },
    { method: "work_layout.take", class: 2, exposure: nobody },
    { method: "workspace.folders", ...reads },
  ]);
});

test("inbox_assistant_coverage: tools read the list without what others wrote", () => {
  const tables = readTables(committed("U50.toml"), () => {});
  const nobody = { assistant: false, mcp_look: false, mcp_change: false };
  const assistant = { ...nobody, assistant: true };
  const everybody = { assistant: true, mcp_look: true, mcp_change: true };
  const entries = tables
    .filter(({ name }) => name === "entry")
    .map(({ values }) => Object.fromEntries(values));
  const reads = { class: 1, reads: true };
  expect(entries).toMatchObject([
    // The user clicks on the card, which the app fills in by itself.
    { method: "inbox.answer", class: 2, exposure: assistant },
    { method: "inbox.count", ...reads, exposure: assistant },
    { method: "inbox.items", ...reads, exposure: nobody },
    {
      method: "inbox.later",
      class: 1,
      undo: "inbox.unlater",
      exposure: assistant,
    },
    { method: "inbox.list", ...reads, exposure: everybody },
    { method: "inbox.news", ...reads, exposure: nobody },
    {
      method: "inbox.unlater",
      class: 1,
      undo: "inbox.later",
      exposure: assistant,
    },
  ]);
  const changes = entries.filter((entry) => !("reads" in entry));
  expect(changes).toMatchObject([
    { method: "inbox.answer" },
    { method: "inbox.later" },
    { method: "inbox.unlater" },
  ]);
});

test("documents_registry: a tool changes nothing of the user's by itself", () => {
  const tables = readTables(committed("U94.toml"), () => {});
  const nobody = { assistant: false, mcp_look: false, mcp_change: false };
  const everybody = { assistant: true, mcp_look: true, mcp_change: true };
  const changes = { ...everybody, mcp_look: false };
  const of = (table: string) =>
    tables
      .filter(({ name }) => name === table)
      .map(({ values }) => Object.fromEntries(values));
  const reads = { class: 1, reads: true, exposure: everybody };
  const goesBack = { class: 1, exposure: changes };
  expect(of("entry")).toMatchObject([
    { method: "docs.archive", ...goesBack, undo: "docs.unarchive" },
    { method: "docs.changes", ...reads },
    { method: "docs.create", ...goesBack, undo: "docs.archive" },
    // What touches the user's words waits, so this one needs no question.
    { method: "docs.edit", ...goesBack, undo: "docs.edit" },
    { method: "docs.get", ...reads },
    { method: "docs.history", ...reads },
    { method: "docs.leave", class: 2, exposure: nobody },
    { method: "docs.list", ...reads },
    { method: "docs.move", ...goesBack, undo: "docs.move" },
    { method: "docs.purge", class: 3, exposure: changes },
    { method: "docs.rename", class: 2, exposure: changes },
    {
      method: "docs.restore",
      class: 2,
      exposure: { ...nobody, assistant: true },
    },
    { method: "docs.save", class: 2, exposure: nobody },
    { method: "docs.take", class: 2, exposure: nobody },
    { method: "docs.unarchive", ...goesBack, undo: "docs.archive" },
  ]);
  expect(of("app")).toMatchObject([{ method: "docs.seen" }]);
});

test("only the app uses these fifteen", () => {
  // Written out again, so that adding one takes a second look.
  expect(ONLY_THE_APP).toEqual([
    "docs.seen",
    "engine.ping",
    "events.subscribe",
    "events.unsubscribe",
    "files.unwatch",
    "files.watch",
    "pr.unwatch",
    "pr.watch",
    "terminal.attach",
    "terminal.bind_stream",
    "terminal.detach",
    "terminal.resize",
    "work_layout.adopt",
    "work_layout.file_ref",
    "work_layout.touch",
  ]);
});
