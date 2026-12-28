import { expect, test } from "vitest";
import { withEdits } from "./edits.ts";

const TEXT = "# Retries\n\nOne queue.\nWait 1 s.\n";

test("each passage is changed where it is, in any order", () => {
  expect(
    withEdits(TEXT, [
      { old: "Wait 1 s.", new: "Wait 1 s, then 4 s." },
      { old: "One queue.\n", new: "" },
    ]),
  ).toBe("# Retries\n\nWait 1 s, then 4 s.\n");
});

test("what is added begins on a line of its own", () => {
  expect(withEdits("One.", [{ old: null, new: "Two." }])).toBe("One.\nTwo.");
  expect(withEdits("One.\n", [{ old: null, new: "Two." }])).toBe("One.\nTwo.");
  expect(withEdits("", [{ old: null, new: "Two." }])).toBe("Two.");
});

test("one that has no place any more makes nothing of the text", () => {
  expect(
    withEdits(TEXT, [
      { old: "One queue.", new: "Two queues." },
      { old: "Three queues.", new: "" },
    ]),
  ).toBeUndefined();
});
