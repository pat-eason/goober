import { expect, test, vi } from "vitest";
import { TOOL_NAMES } from "../../tools/names.ts";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { goneOf } = await import("./coding-run.tsx");

const NOW = new Date(2026, 11, 28, 15, 0).getTime();
const TOOL = TOOL_NAMES.claude;
const run = {
  tool: "claude",
  state: "ended",
  changed_at: new Date(2026, 11, 28, 12, 16).getTime(),
  can_resume: true,
} as const;

test("one without a screen says when it ended, and that nothing is lost", () => {
  // The space before PM is another one in some versions of the clock's words.
  const says = (it: Parameters<typeof goneOf>[0]) =>
    goneOf(it, NOW).replaceAll("\u202f", " ");
  expect(says(run)).toBe(
    `${TOOL} ended at 12:16 PM. Its screen is gone, but the conversation is still there.`,
  );
  expect(says({ ...run, can_resume: false })).toBe(
    `${TOOL} ended at 12:16 PM, and its screen is gone.`,
  );
  // Nobody saw that one end.
  expect(says({ ...run, state: "lost" })).toMatch(
    /ended when Goober's engine stopped\. Its screen/,
  );
});
