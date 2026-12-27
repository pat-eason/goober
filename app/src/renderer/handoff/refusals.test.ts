import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, vi } from "vitest";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { NO_TOOL, refusalOf } = await import("./refusals.ts");

const BOTH = { tool: "claude", other: "codex" };
const ONE = { tool: "claude", other: undefined };

const protocol = readFileSync(
  join(import.meta.dirname, "../../../../docs/PROTOCOL.md"),
  "utf8",
);

/** The codes in the first column of a table after the last of these headings. */
function codesUnder(...headings: string[]): string[] {
  let part = protocol;
  for (const heading of headings) part = part.split(`\n${heading}\n`)[1] ?? "";
  const rows = part.split(/\n#/)[0]?.match(/^\|.*\|$/gm) ?? [];
  return rows
    .flatMap((row) => row.split("|")[1]?.match(/`[a-z_]+`/g) ?? [])
    .map((code) => code.slice(1, -1));
}

/** Everything that a preview, a confirmation or a start can fail with. */
const lists = [
  codesUnder("### Errors of a handoff"),
  codesUnder("## Coding runs", "### Errors"),
  codesUnder("## Terminals", "### Errors"),
  codesUnder("### Errors of repositories and worktrees"),
  codesUnder("### Errors of the tasks"),
];
const codes = new Set([
  ...lists.flat(),
  // Those that are the same for every method, and what the app says itself.
  "bad_params",
  "connection_lost",
  "internal",
  "no_click",
  "not_connected",
  "response_too_large",
  "too_many_requests",
  "unknown_method",
  "engine_stopping",
  "folder_not_found",
  "folder_not_a_folder",
  "folder_not_readable",
  "folder_unreadable",
  "folder_changed",
  "folder_link_loop",
]);

test("no refusal shows its code, and each has a sentence and a way on", () => {
  // So a change of the document cannot make this pass by finding nothing.
  expect(lists.filter((some) => some.length < 5)).toEqual([]);
  for (const code of [...codes, "brand_new", "constructor", "__proto__", ""]) {
    for (const about of [BOTH, ONE, { tool: undefined, other: undefined }]) {
      const { words, way } = refusalOf(code, about);
      expect(words, code).toMatch(/^(macOS|[A-Z])[^_`]+\.$/);
      expect(words.length, code).toBeLessThan(200);
      if (code !== "") expect(words, code).not.toContain(`"${code}"`);
      expect(way, code).toMatch(/^[a-z_]+$/);
    }
  }
});

test("each one that the engine has for a handoff has words of its own", () => {
  const { words: unknown } = refusalOf("brand_new", BOTH);
  const without = codesUnder("### Errors of a handoff").filter(
    (code) => refusalOf(code, BOTH).words === unknown,
  );
  expect(without).toEqual([]);
});

test("with another tool there it is the way on, and without one the settings", () => {
  for (const code of [
    "coding_tool_unknown",
    "coding_tool_not_found",
    "coding_tool_silent",
    "coding_tool_too_old",
    "codex_version_unsupported",
  ]) {
    expect(refusalOf(code, BOTH)).toMatchObject({
      words: expect.stringContaining("Claude Code"),
      way: "other_tool",
    });
    expect(refusalOf(code, { tool: "codex", other: undefined })).toMatchObject({
      words: expect.stringContaining("Codex"),
      way: code === "coding_tool_silent" ? "look" : "tools",
    });
  }
  expect(NO_TOOL.way).toBe("tools");
});

test("the way on is where it can be helped", () => {
  const way = (code: string) => refusalOf(code, BOTH).way;
  expect(way("handoff_too_large")).toBe("edit");
  expect(way("project_has_no_folder")).toBe("project");
  expect(way("session_not_open")).toBe("open_session");
  expect(way("project_closed")).toBe("project_settings");
  expect(way("thread_closed")).toBe("without_thread");
  expect(way("tasks_changed")).toBe("check");
  expect(way("login_shell_silent")).toBe("look");
});
