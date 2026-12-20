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
  // Threads.
  "branch_point_empty",
  "branch_point_not_in_thread",
  "branch_point_not_ready",
  "merge_stale",
  "merge_target_busy",
  "merge_target_changed",
  "price_changed",
  "thread_busy",
  "thread_closed",
  "thread_depth_limit",
  "thread_empty",
  "thread_not_found",
  "thread_parked",
  // The files of a workspace.
  "file_in_git",
  "file_is_link",
  "file_not_a_folder",
  "file_not_downloaded",
  "file_not_found",
  "file_not_readable",
  "file_not_regular",
  "file_path_invalid",
  "files_timeout",
  "not_subscribed",
  "watch_failed",
  "watch_limit",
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
  "coding_run_not_found",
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

/** The codes in the first column of the table after a heading. */
function codesUnder(heading: string, rows = /./): string[] {
  const [, part = ""] = protocol.split(`\n${heading}\n`);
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
    codesUnder("### Errors of the settings"),
    codesUnder("### Errors of the chat"),
    codesUnder("### Errors of the tasks"),
    codesUnder("### Errors of the search"),
    // What `provider.test` answers with. The others are ends of a reply.
    codesUnder("### How a reply ends", /provider|request|^\| `billing`/),
  ];
  // So a change of the document cannot make this pass by finding nothing.
  expect(found.map((codes) => codes.length > 4)).toEqual(Array(9).fill(true));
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
