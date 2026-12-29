import type { SkillEntry, SkillRef } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const {
  afterName,
  choose,
  nameFirst,
  nameIn,
  nameIs,
  ownPart,
  skillFor,
  slashAt,
} = await import("./data.ts");

const LINE = { session: "s" };
const entry = (
  name: string,
  place: SkillRef["place"] = "claude_skills",
  folder_id: string | null = "ws_1",
): SkillEntry => ({
  skill: { name, place, folder_id },
  folder: null,
  description: null,
  hint: null,
  bytes: 10,
});

/** The text with a bar where the caret is. */
const at = (text: string, begun = "") => {
  const caret = text.indexOf("|");
  return slashAt(text.replace("|", ""), caret, begun)?.part;
};

test("a slash counts at the beginning of a message and nowhere else", () => {
  expect(at("/|")).toBe("");
  expect(at("  \n/pla|")).toBe("pla");
  expect(at("/pl|an")).toBe("pl");
  expect(at("/web:pa|ge the garden")).toBe("web:pa");
  expect(at("/plan| the garden")).toBe("plan");
  // The caret is before it, or the user goes on after it.
  expect(at("|/plan")).toBeUndefined();
  expect(at("/plan\n|")).toBeUndefined();
  expect(at("/plan | the garden")).toBeUndefined();
  // What the user can do here can have several words, while nothing is behind them.
  expect(at("/start a thr|")).toBe("start a thr");
  expect(at("/start |")).toBe("start ");
  expect(at("/start one with everybody in here|")).toBeUndefined();
  expect(at("see /pl|")).toBeUndefined();
  expect(at("and\n/pl|")).toBeUndefined();
  // A path is none.
  expect(at("/usr/lo|cal is full")).toBeUndefined();
  expect(at("/usr|/local is full")).toBeUndefined();
  expect(at("//pl|")).toBeUndefined();
});

test("what the app has put into the field doesn't count", () => {
  expect(at("@margo /pl|", "@margo ")).toBe("pl");
  expect(at("@margo hello /pl|", "@margo ")).toBeUndefined();
  expect(at("@margo /pl|")).toBeUndefined();
  expect(ownPart("@margo /plan", "@margo ")).toBe("/plan");
  expect(ownPart("/plan", "@margo ")).toBe("/plan");
  // The whole word, wherever the caret is in it.
  const { from, to } = slashAt("@margo /plan it", 9, "@margo ") ?? {};
  expect([from, to]).toEqual([7, 12]);
});

test("the name of a skill is sent first, and who is asked comes last", () => {
  expect(nameFirst("/plan it", "@margo ")).toBe("/plan it");
  expect(nameFirst("@margo /plan it", "@margo ")).toBe("/plan it @margo");
  expect(nameFirst("@margo /plan", "@margo ")).toBe("/plan @margo");
  // A block of code at the end stays one.
  expect(nameFirst("@margo /plan\n```\na\n```", "@margo ")).toBe(
    "/plan\n```\na\n```\n\n@margo",
  );
});

test("a name is what is between the slash and the first space", () => {
  expect(nameIn("/web:page v1.2")).toBe("web:page");
  expect(nameIn(" /gießen")).toBe("gießen");
  expect(nameIn("/")).toBeUndefined();
  expect(nameIn("/ plan")).toBeUndefined();
  expect(nameIn("/usr/local")).toBeUndefined();
  expect(nameIn("/50%")).toBeUndefined();
  expect(afterName("/plan\nthe garden")).toBe("\nthe garden");
  expect(afterName("plan the garden")).toBe("plan the garden");
});

test("of two with one name the first is meant, until the user chooses", () => {
  const [ours, mine] = [entry("plan"), entry("plan", "agents_skills", null)];
  const all = [entry("water"), ours, mine];
  expect(skillFor(LINE, "/plan it", all)).toBe(ours);
  choose(LINE, mine.skill);
  expect(skillFor(LINE, "/plan it", all)).toBe(mine);
  // It is about that name, in that field.
  expect(skillFor(LINE, "/water it", all)).toBe(all[0]);
  expect(skillFor({ session: "other" }, "/plan it", all)).toBe(ours);
  expect(skillFor(LINE, "/planning", all)).toBeUndefined();
  expect(skillFor(LINE, "plan it", all)).toBeUndefined();
});

test("no other one takes the place of the one that was chosen", () => {
  const [ours, mine] = [entry("plan"), entry("plan", "agents_skills", null)];
  choose(LINE, mine.skill);
  expect(skillFor(LINE, "/plan it", [ours])).toBe("gone");
  expect(skillFor(LINE, "/plan it", [])).toBe("gone");
  // As long as nobody has said what there is, nobody knows.
  expect(skillFor(LINE, "/plan it", undefined)).toBeUndefined();
  // Until the user writes another name, or chooses again.
  nameIs(LINE, "plan");
  expect(skillFor(LINE, "/plan it", [ours])).toBe("gone");
  nameIs(LINE, "pla");
  expect(skillFor(LINE, "/plan it", [ours])).toBe(ours);
  choose(LINE, mine.skill);
  nameIs(LINE, undefined);
  expect(skillFor(LINE, "/plan it", [ours, mine])).toBe(ours);
});
