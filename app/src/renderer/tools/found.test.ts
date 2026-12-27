import type { CodingToolChecked } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

/** What was asked and is not answered yet, the oldest first. */
let asked: { tool: string; answer(outcome: object): void }[] = [];
vi.stubGlobal("window", {
  goober: {
    onStatus: () => {},
    invoke: (_method: string, { tool }: { tool: string }) =>
      new Promise((answer) => asked.push({ tool, answer })),
  },
});
const { lookAgain, lookIfOld, lookNow, useLooks } = await import("./found.ts");

const checked: CodingToolChecked = {
  version: "1.2.3",
  too_old: false,
  oldest: "1.0.0",
  unsupported: false,
  path: "/opt/bin/codex",
  at_path: false,
};
const ready = { is: "ready", version: "1.2.3" };
const answer = (part: Partial<CodingToolChecked> = {}) =>
  asked.shift()?.answer({ result: { ...checked, ...part } });
const refuse = (code: string) =>
  asked.shift()?.answer({ error: { code, message: "" } });
/** Until whoever waited for the answer has it. */
const settle = () => vi.advanceTimersByTimeAsync(0);
const codex = () => useLooks.getState().codex;

/** Each test has a day of its own, so what an earlier one found is old. */
let day = 0;
beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(Date.UTC(2030, 0, ++day));
  useLooks.setState({ claude: {}, codex: {} });
  asked = [];
});
afterEach(() => vi.useRealTimers());

test("it asks once, and then not before the answer is old", async () => {
  lookIfOld("codex");
  lookIfOld("codex");
  expect(asked).toHaveLength(1);
  answer();
  await settle();
  expect(codex().found).toMatchObject(ready);
  await vi.advanceTimersByTimeAsync(4 * 60_000);
  lookIfOld("codex");
  expect(asked).toHaveLength(0);

  // Then it asks, and what is shown stays until there is another answer.
  await vi.advanceTimersByTimeAsync(2 * 60_000);
  lookIfOld("codex");
  expect(asked).toHaveLength(1);
  expect(codex().found).toMatchObject(ready);
  refuse("coding_tool_not_found");
  await settle();
  expect(codex().found).toEqual({ is: "missing" });
});

test("somebody who has just installed it sees that when they come back", async () => {
  lookIfOld("codex");
  refuse("coding_tool_not_found");
  await settle();
  // Going to and fro doesn't start a shell each time.
  await vi.advanceTimersByTimeAsync(2_000);
  lookIfOld("codex");
  expect(asked).toHaveLength(0);
  await vi.advanceTimersByTimeAsync(4_000);
  lookIfOld("codex");
  answer();
  await settle();
  expect(codex().found).toMatchObject(ready);
});

test("whoever asks on another page keeps what was found, and gets an answer now", async () => {
  lookIfOld("codex");
  refuse("coding_tool_not_found");
  await settle();
  // The same moment, and it is asked all the same.
  lookNow("codex");
  expect(asked).toHaveLength(1);
  expect(codex().found).toEqual({ is: "missing" });
  answer();
  await settle();
  expect(codex().found).toMatchObject(ready);
});

test("a shell that hangs is not started again soon", async () => {
  lookIfOld("codex");
  refuse("login_shell_silent");
  await settle();
  expect(codex().found).toEqual({ is: "shell" });
  await vi.advanceTimersByTimeAsync(50_000);
  lookIfOld("codex");
  expect(asked).toHaveLength(0);
  await vi.advanceTimersByTimeAsync(20_000);
  lookIfOld("codex");
  expect(asked).toHaveLength(1);
  refuse("login_shell_silent");
});

test("it says when it takes long, and stops saying so", async () => {
  lookIfOld("codex");
  await vi.advanceTimersByTimeAsync(3_900);
  expect(codex().slow).toBeUndefined();
  await vi.advanceTimersByTimeAsync(200);
  expect(codex()).toEqual({ slow: true });
  expect(useLooks.getState().claude.slow).toBeUndefined();
  answer();
  await settle();
  expect(codex().slow).toBeUndefined();
});

test("who asks again gets the last answer, whatever comes first", async () => {
  lookIfOld("codex");
  const before = asked.shift();
  const second = lookAgain("codex");
  expect(codex()).toEqual({});
  answer({ version: "2.0.0", at_path: true });
  expect(await second).toMatchObject({ version: "2.0.0", at_path: true });
  // The one from before the user has set another path comes now.
  before?.answer({ error: { code: "coding_tool_not_found", message: "" } });
  await settle();
  expect(codex().found).toMatchObject({ version: "2.0.0" });
});

test("each way that it can end", async () => {
  const end = async (tell: () => void) => {
    const found = lookAgain("codex");
    tell();
    return found;
  };
  const is = async (tell: () => void) => (await end(tell))?.is;
  expect(await is(() => answer({ too_old: true }))).toBe("too_old");
  expect(await is(() => answer({ unsupported: true }))).toBe("unsupported");
  expect(await is(() => refuse("coding_tool_silent"))).toBe("silent");
  expect(await end(() => refuse("brand_new"))).toEqual({
    is: "failed",
    problem: expect.stringContaining("brand_new"),
  });
  // That is about the engine and says nothing about the tool.
  expect(await is(() => refuse("connection_lost"))).toBeUndefined();
  lookIfOld("codex");
  expect(asked).toHaveLength(1);
});
