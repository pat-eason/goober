// No sentence has the name of a coding tool in it: whoever uses another one
// would read about a program that they don't have. The names are in names.ts,
// and in each tool's own part of the engine.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import {
  ASKS_FOR_TRUST,
  canPark,
  isRunnable,
  MAKERS,
  nameOf,
  RUNNABLE,
  TOOL_NAMES,
} from "./names.ts";

const REPO = join(import.meta.dirname, "../../../..");

/** "pi" is in too many words. The model families are no coding tools. */
const NAMES = Object.values(TOOL_NAMES).filter((name) => name.length > 2);
const WRITTEN_OUT = new RegExp(
  `\\b(?:${NAMES.join("|")}|Claude(?! (?:Opus|Sonnet|Haiku|Fable)\\b))\\b`,
);

const BLOCK_COMMENT = /\/\*[\s\S]*?\*\//g;
/** Not the slashes of an address. */
const LINE_COMMENT = /(?<!:)\/\/.*$/gm;

const uncommented = (text: string): string =>
  text.replace(BLOCK_COMMENT, "").replace(LINE_COMMENT, "");

/** A window shows most of what is in its files, also outside of quotes. */
const inApp = (text: string): string[] =>
  uncommented(text)
    .split("\n")
    .filter((line) => WRITTEN_OUT.test(line));

/** Of the engine, what is in quotes can reach somebody. Its own tests can't. */
function inEngine(text: string): string[] {
  const [code = ""] = text.split(/#\[cfg\(test\)\]\s*mod \w+ \{/);
  const quoted = uncommented(code)
    .replaceAll(`'"'`, "")
    .match(/"(?:[^"\\]|\\[\s\S])*"/g);
  return (quoted ?? []).filter(
    // What a tool is stored as is no sentence.
    (each) => WRITTEN_OUT.test(each) && !(each.slice(1, -1) in TOOL_NAMES),
  );
}

const inRegistry = (text: string): string[] =>
  text
    .split("\n")
    .filter((line) => !line.startsWith("#") && WRITTEN_OUT.test(line));

async function filesIn(folder: string, name: RegExp): Promise<string[]> {
  const all = await readdir(join(REPO, folder), { recursive: true });
  return all
    .filter((path) => name.test(path))
    .map((path) => join(folder, path).replaceAll("\\", "/"));
}

async function search(
  paths: string[],
  find: (text: string) => string[],
): Promise<string[]> {
  const found = await Promise.all(
    paths.map(async (path) => {
      const text = await readFile(join(REPO, path), "utf8");
      return find(text).map((line) => `${path}: ${line.trim()}`);
    }),
  );
  return found.flat();
}

describe("no sentence has the name of a coding tool written out", () => {
  test("in the app", async () => {
    const paths = (await filesIn("app/src", /\.tsx?$/)).filter(
      (path) =>
        !/\.test\.tsx?$/.test(path) &&
        path !== "app/src/renderer/tools/names.ts",
    );
    expect(paths.length).toBeGreaterThan(200);
    expect(paths).toContain("app/src/renderer/tools/words.ts");
    expect(await search(paths, inApp)).toEqual([]);
  });

  test("in the engine and in what it shares", async () => {
    // Each tool's own part has its name, and nothing else that anybody reads.
    const paths = (await filesIn("crates", /\/src\/.*\.rs$/)).filter(
      (path) =>
        !path.startsWith("crates/goober-agents/") && !/tests?\.rs$/.test(path),
    );
    expect(paths.length).toBeGreaterThan(100);
    expect(paths).toContain("crates/goober-engine/src/services/agents.rs");
    expect(await search(paths, inEngine)).toEqual([]);
  });

  test("in what tools outside of Goober are told", async () => {
    const paths = await filesIn("tools/registry", /\.toml$/);
    expect(paths.length).toBeGreaterThan(5);
    expect(await search(paths, inRegistry)).toEqual([]);
  });

  test.each([
    [inApp, `<p>Codex needs you.</p>`],
    [inApp, `      Start Claude Code in a project`],
    [inApp, `const text = "Claude asks for permission";`],
    [inApp, "const text = `Start it in opencode`;"],
    [inApp, `const text = "See https://example.com, in Codex";`],
    [inEngine, `Err(refuse("no_tool", "Codex is not installed"))`],
    [
      inEngine,
      `match c { '"' => 1, _ => 2 }; let text = "ask\\n Claude Code";`,
    ],
    [inRegistry, `description = "Start Claude Code"`],
  ])("%o finds %s", (find, text) => {
    expect(find(text)).toHaveLength(1);
  });

  test.each([
    [inApp, `// Codex reports nothing before that.`],
    [inApp, `/** What Claude Code\n * and Codex say. */`],
    [inApp, `const models = ["Claude Opus", "Claude Sonnet 5.6"];`],
    [inApp, `const ASKS: Runnable = "codex";`],
    [inEngine, `struct Codex; // "Codex"`],
    [inEngine, `Opencode = "opencode",`],
    [
      inEngine,
      `fn a() {}\n#[cfg(test)]\nmod tests { const A: &str = "Codex"; }`,
    ],
    [inRegistry, `# What a tool may do with Codex.`],
  ])("%o leaves %s alone", (find, text) => {
    expect(find(text)).toEqual([]);
  });
});

test("a name comes from the tool, whatever that is", () => {
  expect(RUNNABLE.map(nameOf)).toEqual([TOOL_NAMES.claude, TOOL_NAMES.codex]);
  expect(nameOf("opencode")).toBe(TOOL_NAMES.opencode);
  // From an engine that is newer than this window.
  for (const tool of ["brand-new", "constructor", "__proto__"]) {
    expect(nameOf(tool)).toBe(tool);
    expect(isRunnable(tool)).toBe(false);
  }
});

test("what differs between the tools", () => {
  expect(RUNNABLE.filter((tool) => !canPark(tool))).toEqual(["codex"]);
  expect(ASKS_FOR_TRUST).toBe("codex");
  for (const tool of RUNNABLE)
    expect(new URL(MAKERS[tool]).protocol).toBe("https:");
});
