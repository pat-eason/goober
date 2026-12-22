import { expect, test, vi } from "vitest";
import { part } from "./blocks.ts";

vi.mock("../../nav/data/asked.ts", () => ({ Asked: class {} }));
vi.mock("../../shell/engine.ts", () => ({ call: () => {} }));

const ONE = "- Plant the beans | Two rows | done when: they grow";
const TWO = "- Water them | | done when: ";

test("the list at the end is taken from the text", () => {
  expect(part(`We agree.\n\nTASKS:\n${ONE}\n${TWO}\n`)).toEqual({
    before: "We agree.\n",
    list: `${ONE}\n${TWO}`,
  });
  expect(part(`TASKS:\n${ONE}`)).toEqual({ before: "", list: ONE });
  // One that the engine could not read is in the list too, so that it is shown.
  expect(part("Yes.\nTASKS:\n- no bars in it")?.list).toBe("- no bars in it");
});

test("while it is being written the list grows and the text before it doesn't", () => {
  const whole = `We agree.\n\nTASKS:\n${ONE}\n${TWO}\n`;
  const from = whole.indexOf("TASKS:\n") + "TASKS:\n".length;
  for (let end = from; end <= whole.length; end++)
    expect(part(whole.slice(0, end))?.before, String(end)).toBe("We agree.\n");
});

test("nothing is taken from a text when something would be left out by that", () => {
  for (const text of [
    "",
    "We agree.",
    "TASKS",
    ` TASKS:\n${ONE}`,
    `**TASKS:**\n${ONE}`,
    `We agree on the TASKS:\n${ONE}`,
    `TASKS:\n${ONE}\nThat is all.`,
    `TASKS:\n${ONE}\n\nThat is all.`,
    `TASKS:\n${ONE}\n  in the garden`,
    `TASKS:\n${ONE}\nTASKS:\n${TWO}`,
    `\`\`\`\nTASKS:\n${ONE}\n\`\`\``,
    // With a question to the user the engine takes neither.
    `DECISION: Which ones?\n- Red\n- Blue\n\nTASKS:\n${ONE}`,
    `> DECISION: Which ones?\n\nTASKS:\n${ONE}`,
  ])
    expect(part(text), text).toBeUndefined();
});
