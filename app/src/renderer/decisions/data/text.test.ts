import { expect, test } from "vitest";
import { partQuestion } from "./text.ts";

const whole = `Two ways.

DECISION: What do we plant in the shade?
- Beans, two rows
- Ferns | by @moss
take: 1 | because: beans can be eaten
`;

test("the question and its answers are taken from the end of a text", () => {
  expect(partQuestion(whole)).toEqual({
    before: "Two ways.\n",
    question: "What do we plant in the shade?",
    answers: ["Beans, two rows", "Ferns | by @moss"],
    take: "1 | because: beans can be eaten",
  });
  expect(partQuestion("DECISION: Left?\n- a\n- b")?.take).toBeUndefined();
  expect(partQuestion("DECISION: Left?\n- a\n- b")?.before).toBe("");
});

test("it is taken out at every moment while it is being written", () => {
  const from = whole.indexOf("DECISION:") + "DECISION:".length;
  for (let end = from; end <= whole.length; end += 1)
    expect(partQuestion(whole.slice(0, end))?.before, String(end)).toBe(
      "Two ways.\n",
    );
});

test("nothing is taken out that would be left out by that", () => {
  const texts = [
    "No question",
    "  DECISION: not at the first column\n- a\n- b",
    "> DECISION: in a quote\n> - a\n> - b",
    "DECISION: one\n- a\n- b\nDECISION: two\n- a\n- b",
    "DECISION: q\n- a\n- b\nSomething after it.",
    "DECISION: q\n- a\ntake: 1\n- b",
    "DECISION: q\n- a\n- b\n\nTASKS:\n- One",
  ];
  for (const text of texts) expect(partQuestion(text), text).toBeUndefined();
});
