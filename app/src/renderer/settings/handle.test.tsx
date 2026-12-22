import { describe, expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { suggestHandle, wrongHandle } = await import("./handle.ts");

const NOBODY = new Set<string>();

describe("the handle that a name suggests", () => {
  test.each([
    ["Margo", "margo"],
    ["Big Margo", "big-margo"],
    ["  José  ", "jose"],
    ["Grüße", "gruesse"],
    ["3rd Reviewer", "rd-reviewer"],
    ["M", "agent"],
    ["マーゴ", "agent"],
    ["--", "agent"],
    ["Goober", "goober2"],
    ["", ""],
    ["   ", ""],
  ])("%j is %j", (name, handle) => {
    expect(suggestHandle(name, NOBODY)).toBe(handle);
  });

  test("the next one gets a number", () => {
    const taken = new Set(["margo"]);
    expect(suggestHandle("Margo", taken)).toBe("margo2");
    taken.add("margo2");
    expect(suggestHandle("Margo", taken)).toBe("margo3");
  });

  test("a long name is cut so that the engine takes it, with its number", () => {
    const name = "a".repeat(60);
    const first = suggestHandle(name, NOBODY);
    expect(first).toBe("a".repeat(32));
    const second = suggestHandle(name, new Set([first]));
    expect(second).toBe(`${"a".repeat(31)}2`);
    expect(wrongHandle(second)).toBeUndefined();
  });
});

test("what the app can say about a handle by itself", () => {
  expect(wrongHandle("margo")).toBeUndefined();
  expect(wrongHandle("m_1-x")).toBeUndefined();
  for (const wrong of ["", "m", "Margo", "1margo", "mar go", "a".repeat(33)])
    expect(wrongHandle(wrong)).toBe("handle_invalid");
  expect(wrongHandle("goober")).toBe("handle_reserved");
});
