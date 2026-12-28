import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { withFold } = await import("./folds.ts");

const always = () => true;

test("one is folded once, and what was deleted is forgotten", () => {
  expect(withFold(["p1", "c1"], ["p1", "p2"], true, always)).toEqual([
    "c1",
    "p1",
    "p2",
  ]);
  expect(withFold(["p1", "p2", "c1"], ["p2"], false, always)).toEqual([
    "p1",
    "c1",
  ]);
  const isThere = (id: string) => id !== "c1";
  expect(withFold(["p1", "c1"], ["p3"], true, isThere)).toEqual(["p1", "p3"]);
});

test("of more than the engine takes, the latest are kept", () => {
  const many = Array.from({ length: 2_000 }, (_, at) => `p${at}`);
  const now = withFold(many, ["last"], true, always);
  expect(now).toHaveLength(2_000);
  expect(now[0]).toBe("p1");
  expect(now.at(-1)).toBe("last");
});
