import type { SkillEntry, SkillRef } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { fitOf, fitting } = await import("./list.tsx");
const { goesAlong, whatIsMissing, whereFrom } = await import("./words.ts");

test("a name fits by its beginning, and by that of a word in it", () => {
  expect(fitOf("create-plan", "create-plan")).toBe(0);
  expect(fitOf("Find here", "find here")).toBe(0);
  expect(fitOf("create-plan", "cre")).toBe(1);
  expect(fitOf("New terminal", "newt")).toBe(1);
  expect(fitOf("create-plan", "PLA")).toBe(2);
  expect(fitOf("web:page", "pa")).toBe(2);
  expect(fitOf("Start a thread", "thr")).toBe(2);
  expect(fitOf("Start a thread", "start a t")).toBe(1);
  expect(fitOf("Plan", "plan it")).toBeUndefined();
  // Not from the middle of a word.
  expect(fitOf("create-plan", "lan")).toBeUndefined();
  expect(fitOf("anything", "")).toBe(1);
});

test("the best is first, and the others stay in their order", () => {
  const all = ["create-plan", "planting", "water", "plan"];
  const found = fitting(all, "plan", (name) => name);
  expect(found.map(({ one }) => one)).toEqual([
    "plan",
    "planting",
    "create-plan",
  ]);
  expect(fitting(all, "", (name) => name).map(({ one }) => one)).toEqual(all);
});

const entry = (
  name: string,
  place: SkillRef["place"],
  folder_id: string | null,
  folder: SkillEntry["folder"] = null,
): SkillEntry => ({
  skill: { name, place, folder_id },
  folder,
  description: null,
  hint: null,
  bytes: 10,
});

test("two with one name say what sets them apart", () => {
  const ours = entry("plan", "claude_skills", "ws_1");
  const mine = entry("plan", "claude_skills", null);
  const other = entry("plan", "codex_skills", null);
  const from = (one: SkillEntry, all: SkillEntry[]) =>
    whereFrom(one, all, "list");
  expect(from(ours, [ours, mine])).toBe("This project");
  expect(from(mine, [ours, mine])).toBe("Your Mac");
  expect(from(mine, [ours, mine, other])).toBe("Your Mac, .claude/skills");
  expect(from(other, [ours, mine, other])).toBe("Your Mac, .codex/skills");
  // With several folders each has its name.
  const web = entry("plan", "claude_skills", "ws_2", { text: "web" });
  expect(from(web, [ours, web])).toContain("web");
});

test("what goes where is one sentence", () => {
  expect(goesAlong("create-plan", undefined, "6 KB", "Anthropic")).toBe(
    "create-plan: 6 KB of instructions go to Anthropic with this message.",
  );
  expect(goesAlong("plan", "your Mac", "6 KB", "Anthropic")).toBe(
    "plan from your Mac: 6 KB of instructions go to Anthropic with this message.",
  );
  expect(goesAlong("plan", undefined, "6 KB", undefined)).toBe(
    "plan: 6 KB of instructions go with this message.",
  );
});

test("a list says that something isn't in it", () => {
  expect(whatIsMissing(0, false)).toBeUndefined();
  expect(whatIsMissing(1, false)).toMatch(/^1 skill can't be used here\./);
  expect(whatIsMissing(2, true)).toMatch(/300 .* 2 skills can't be used here/);
});
