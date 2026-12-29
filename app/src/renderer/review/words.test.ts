import type { ReviewReason } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });

const { NEEDS_A_WORD } = await import("./words.ts");
const { waitingWords } = await import("./send/words.ts");

/** After these it goes only when the user says so again, so they have to know why. */
const STOPPED: readonly (readonly [ReviewReason, string])[] = [
  ["interrupted", "because Claude Code was interrupted."],
  ["run_ended", "because Claude Code has ended."],
  ["reopened", "because Claude Code was closed and opened again."],
  ["not_taken", "because Claude Code didn't take it."],
  [
    "folder_changed",
    "because the folder that Claude Code works in was moved or replaced.",
  ],
];

test("what stopped says why, and has the button to send it", () => {
  expect(NEEDS_A_WORD).toEqual(STOPPED.map(([reason]) => reason));
  for (const [reason, why] of STOPPED) {
    const say = (count: number) => waitingWords(count, reason, "Claude Code");
    expect(say(0)).toBe(`Your text waits, ${why}`);
    expect(say(1)).toBe(`1 comment waits, ${why}`);
    expect(say(2)).toBe(`2 comments wait, ${why}`);
  }
});
