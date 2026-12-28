import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { beforeAll, expect, test, vi } from "vitest";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { explain, explainAside, explainBlock, explainCode, explainUndone } =
  await import("./problems.ts");
const { EngineError } = await import("../../shell/engine.ts");

/** Codes of methods that no screen calls yet. Whoever does takes them off. */
const LATER = [
  // Opening a thread again that was let go.
  "thread_not_discarded",
  // How a reply ends, which its message says in words of its own.
  "agent_changed",
  // Starting a coding tool with a text.
  "prompt_empty",
  "prompt_too_long",
  // What only agents and tools do: they change passages, and the user the text.
  "edit_empty",
  "edits_too_long",
  "no_edits",
  "no_match",
  "overlapping_edits",
  "several_matches",
  "too_many_edits",
  // For the assistant and for tools outside of Goober.
  "setting_contrast",
  "setting_needs_card",
  "setting_not_for_tools",
  "setting_too_many_changes",
];

const UNKNOWN = /^That didn't work/;
let protocol: string;
beforeAll(async () => {
  const path = join(import.meta.dirname, "../../../../../docs/PROTOCOL.md");
  protocol = await readFile(path, "utf8");
});

/**
 * The codes in the first column of the table after a heading. `chapter` is for
 * a heading that more than one of them has.
 */
function codesUnder(heading: string, rows = /./, chapter = ""): string[] {
  const [, within = ""] = chapter
    ? protocol.split(`\n${chapter}\n`)
    : ["", protocol];
  const [, part = ""] = within.split(`\n${heading}\n`);
  const table = part.split(/\n#/)[0]?.match(/^\|.*\|$/gm) ?? [];
  const codes = table
    .filter((row) => rows.test(row))
    .flatMap((row) => row.split("|")[1]?.match(/`([a-z_]+)`/g) ?? []);
  return codes.map((code) => code.slice(1, -1));
}

test("every error that the protocol lists has words of its own", () => {
  const found = [
    codesUnder("### Errors"),
    codesUnder("### Errors of repositories and worktrees"),
    // Why a setup ended, with the events of the table before them.
    codesUnder("### From `creating` to `ready`").filter((code) =>
      /^(setup|engine|workspace|copy_not)_/.test(code),
    ),
    codesUnder("### Errors of files"),
    codesUnder("### Errors of changes"),
    codesUnder("### Errors of the settings"),
    codesUnder("### Errors of the chat"),
    codesUnder("### Errors of the tasks"),
    codesUnder("### Errors of the decisions"),
    codesUnder("### Errors of plan documents"),
    codesUnder("### Errors of the search"),
    codesUnder("### Errors", /./, "## Coding runs"),
    codesUnder("### Errors of a handoff"),
    codesUnder("### Errors of the work area"),
    // What `provider.test` answers with. The others are ends of a reply.
    codesUnder("### How a reply ends", /provider|request|^\| `billing`/),
  ];
  // So a change of the document cannot make this pass by finding nothing.
  expect(found.filter((codes) => codes.length < 5)).toEqual([]);
  const codes = found
    .flat()
    .concat([
      "bad_params",
      "bad_request",
      "connection_lost",
      "internal",
      "no_click",
      "not_connected",
      "response_too_large",
      "too_many_requests",
      "unknown_method",
    ]);
  const without = codes.filter((code) => UNKNOWN.test(explainCode(code)));
  expect([...new Set(without)].sort()).toEqual(LATER.toSorted());
});

test("a watch that hasn't begun is told as no trouble with the drive", () => {
  for (const code of [
    "files_timeout",
    "watch_limit",
    "watch_failed",
    "not_subscribed",
  ])
    expect(explainCode(code)).not.toMatch(/drive|disk|broken|fail/i);
});

test("it knows whatever can keep a deletion from finishing", () => {
  const codes = codesUnder("### Purging a project").filter(
    (code) => code !== "blocked_by",
  );
  expect(codes.length).toBe(4);
  const unknown = explainBlock("brand_new");
  expect(codes.filter((code) => explainBlock(code) === unknown)).toEqual([]);
});

test("it says what was not done, unless nobody knows", () => {
  const error = (code: string) => new EngineError(code, "");
  expect(explainUndone("Not saved.", error("name_empty"))).toBe(
    "Not saved. It needs a name.",
  );
  expect(explainUndone("Not saved.", error("connection_lost"))).toMatch(
    /^The connection was lost/,
  );
  expect(explainUndone("", error("name_empty"))).toBe("It needs a name.");
});

test("nobody can say yes to a draft, so it says where they can", () => {
  const why = (code: string) =>
    explainAside(new EngineError(code, ""), "Margo", "write it yourself");
  expect(why("plan_usage_credits")).toBe(
    "Your plan is used up, so nothing was sent. Send Margo a message in this session to use your usage credits, which cost money, or write it yourself.",
  );
  expect(why("plan_used_up")).toBe(explainCode("plan_used_up"));
});

test("an unknown code still reads like a sentence", () => {
  const error = new EngineError("brand_new", "for whoever writes a client");
  expect(explain(error)).toBe(
    `That didn't work, and Goober can't explain why. The reason is called "brand_new".`,
  );
  for (const code of ["constructor", "__proto__", ""])
    expect(explainCode(code)).toMatch(UNKNOWN);
  expect(explain(new TypeError("x is undefined"))).not.toContain("undefined");
  expect(explainBlock("brand_new")).toBe("a file still holds some of the text");
  expect(explainBlock(null)).toBe("a file still holds some of the text");
});
