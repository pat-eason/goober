import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { beforeAll, expect, test, vi } from "vitest";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { explain, explainBlock, explainCode, explainUndone } = await import(
  "./problems.ts"
);
const { EngineError } = await import("../../shell/engine.ts");

/** Codes of methods that no screen calls yet. Whoever does takes them off. */
const LATER = [
  // Tasks, and opening a thread again that was let go.
  "check_stale",
  "order_breaks_dependency",
  "suggestion_stale",
  "task_changed",
  "task_limit",
  "task_not_found",
  "task_wrong_state",
  "thread_not_discarded",
  // Confirming tasks, and starting a build with them.
  "confirmation_not_found",
  "handoff_too_large",
  "no_tasks",
  "preview_over",
  "task_text_deleted",
  "tasks_changed",
  "tasks_not_seen",
  "tasks_open",
  "too_many_tasks",
  "tool_unknown",
  // Starting a coding tool, parking its run and going on with it.
  "folder_not_in_project",
  "prompt_empty",
  "prompt_too_long",
  "run_background_unknown",
  "run_busy",
  "run_has_background_work",
  "run_not_running",
  "session_id_unverified",
  "workspace_has_run",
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
    codesUnder("### Errors of the search"),
    codesUnder("### Errors", /./, "## Coding runs"),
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
