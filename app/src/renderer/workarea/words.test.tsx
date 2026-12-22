import type { UnsureWhy, WaitingMark } from "@goober/protocol";
import { expect, test } from "vitest";
import type { TabFacts } from "./kinds/kinds.ts";
import { endedWords, sentenceOn, spokenName } from "./words.ts";

const waiting = (why: string): WaitingMark => ({
  waiting: { why: why as "run_asks", since: 1 },
});
const unsure = (why: string): WaitingMark => ({
  unsure: { why: why as UnsureWhy },
});
const facts = (more: Partial<TabFacts> = {}): TabFacts => ({
  name: "Codex",
  closes: "not_now",
  ...more,
});

test("tab_tooltip: what a mark says is one of a closed list", () => {
  expect(sentenceOn(undefined)).toBeUndefined();
  expect(sentenceOn(waiting("run_asks"))).toBe(
    "The coding tool is asking you something.",
  );
  expect(sentenceOn(waiting("burst_asks"))).toBe(
    "An agent is waiting for your answer to go on.",
  );
  const reasons: UnsureWhy[] = [
    "not_reported",
    "silent",
    "stopped",
    "untracked",
    "not_live",
  ];
  const said = reasons.map((why) => sentenceOn(unsure(why)));
  expect(new Set(said).size).toBe(reasons.length);
  // A newer engine can have more reasons. Their names are never shown.
  for (const mark of [waiting("rm -rf canary"), unsure("rm -rf canary")])
    expect(sentenceOn(mark)).not.toContain("canary");
});

test("a screen reader hears the name, the kind and what goes on", () => {
  const say = (more?: Partial<TabFacts>, mark?: WaitingMark) =>
    spokenName("coding_run", facts(more), mark);
  expect(say()).toBe("Codex, Coding agent");
  expect(say({ works: true })).toBe("Codex, Coding agent, at work");
  expect(say({ works: true }, waiting("run_asks"))).toBe(
    "Codex, Coding agent, waiting for you",
  );
  expect(say({}, unsure("silent"))).toBe(
    "Codex, Coding agent, may be waiting for you",
  );
  expect(say({ over: true })).toBe("Codex, Coding agent, ended");
  expect(
    spokenName(
      "terminal",
      facts({ name: "Terminal", tail: " 3", over: true, status: 2 }),
      undefined,
    ),
  ).toBe("Terminal 3, ended with exit status 2");
  // One that is named after another kind still says which kind it is.
  expect(
    spokenName("terminal", facts({ name: "Coding agent" }), undefined),
  ).toBe("Coding agent, Terminal");
});

test("only a failure says its exit status", () => {
  expect(endedWords({})).toBe("ended");
  expect(endedWords({ status: 1 })).toBe("ended with exit status 1");
});
