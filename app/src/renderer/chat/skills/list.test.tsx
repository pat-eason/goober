import type { SkillEntry, SkillRef } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { Measured } from "./data.ts";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { fateOf, namedBy } = await import("./going.tsx");
const { fitOf, fitting } = await import("./list.tsx");
const { FOLDERS, goesAlong, whatIsMissing, whereFrom } = await import(
  "./words.ts"
);

type Meant = Parameters<typeof fateOf>[2];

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
  const { claude_skills, codex_skills } = FOLDERS;
  expect(claude_skills).not.toBe(codex_skills);
  const all = [ours, mine, other];
  expect(from(mine, all)).toBe(`Your Mac, ${claude_skills}`);
  expect(from(other, all)).toBe(`Your Mac, ${codex_skills}`);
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

test("a skill goes along once it is known which one and how much", () => {
  const plan = entry("plan", "claude_skills", "ws_1");
  const known = { skills: [plan], problem: undefined };
  const measured = (bytes: number, skill = plan.skill): Measured => ({
    skill,
    text: "/plan",
    size: { bytes, filled_in: true },
    problem: undefined,
  });
  const fate = (...[meant, of]: [Meant?, Measured?]) =>
    fateOf("plan", known, meant, of);
  expect(fate(plan)).toEqual({ is: "open" });
  // What was said about another one says nothing about this one.
  const mine = { ...plan.skill, folder_id: null };
  expect(fate(plan, measured(10, mine))).toEqual({ is: "open" });
  const goes = fate(plan, measured(6_000));
  expect(goes).toEqual({ is: "goes", entry: plan, size: "6 KB" });
  const refused = {
    ...measured(0),
    size: undefined,
    problem: "skill_not_text",
  };
  expect(fate(plan, refused)).toEqual({
    is: "refused",
    code: "skill_not_text",
  });
  expect(fate("gone")).toEqual({ is: "gone" });
  expect(fate({ ...plan, bytes: 70_000 })).toEqual({ is: "long" });
  // Nobody has said, nobody could say, there is none, and there is no name.
  const none = (skills?: [], problem?: string, name: string | null = "plan") =>
    fateOf(name ?? undefined, { skills, problem }, undefined, undefined).is;
  expect(none()).toBe("open");
  expect(none(undefined, "skills_timeout")).toBe("unsure");
  expect(none([])).toBe("text");
  expect(none(undefined, "skills_timeout", null)).toBe("text");

  // The same words are the same, and another size or place isn't.
  expect(namedBy(fate(plan, measured(6_100)))).toBe(namedBy(goes));
  expect(namedBy(fate(plan, measured(9_000)))).not.toBe(namedBy(goes));
  const other = fateOf(
    "plan",
    known,
    { ...plan, skill: mine },
    measured(1, mine),
  );
  expect(namedBy(other)).not.toBe(namedBy(goes));
  expect(namedBy(fate("gone"))).not.toBe(namedBy(fate(plan)));
});

test("a list says that something isn't in it", () => {
  expect(whatIsMissing(0, false)).toBeUndefined();
  expect(whatIsMissing(1, false)).toMatch(/^1 skill can't be used here\./);
  expect(whatIsMissing(2, true)).toMatch(/300 .* 2 skills can't be used here/);
});
