import type { CodingRunLive } from "@goober/protocol";
import { describe, expect, test } from "vitest";
import type { Found, Look } from "./found.ts";
import { RUNNABLE, type Runnable, TOOL_NAMES } from "./names.ts";
import {
  absentWords,
  answerWords,
  nextWords,
  noParkWords,
  placeWords,
  projectWords,
  runWords,
} from "./words.ts";

const { claude: CLAUDE, codex: CODEX } = TOOL_NAMES;

const at = {
  version: "1.2.3",
  oldest: "1.4.0",
  path: "/opt/bin/x",
  at_path: false,
};
const FOUND: Record<Found["is"], Found> = {
  ready: { is: "ready", ...at },
  too_old: { is: "too_old", ...at },
  unsupported: { is: "unsupported", ...at },
  missing: { is: "missing" },
  silent: { is: "silent" },
  shell: { is: "shell" },
  failed: { is: "failed", problem: "Something else." },
};
const kinds = Object.keys(FOUND) as Found["is"][];
const looks = (claude?: Found["is"], codex?: Found["is"]) => ({
  claude: { found: claude && FOUND[claude] },
  codex: { found: codex && FOUND[codex] },
});

describe("the answer on top", () => {
  test.each([
    // Not before both are known, or it would say something else in a moment.
    [undefined, undefined, "claude", "Looking for your coding tools."],
    ["ready", undefined, "claude", "Looking for your coding tools."],
    ["ready", "ready", undefined, "Looking for your coding tools."],
    // Neither.
    [
      "missing",
      "missing",
      "claude",
      "You don't have one yet. You can talk with your agents without one.",
    ],
    // One.
    [
      "ready",
      "missing",
      "claude",
      `${CLAUDE} is ready, and new builds use it.`,
    ],
    [
      "missing",
      "ready",
      "claude",
      `${CODEX} is ready. New builds are still set to ${CLAUDE}, which isn't here. Choose ${CODEX} to build with it.`,
    ],
    [
      "too_old",
      "ready",
      "claude",
      `${CODEX} is ready. New builds are still set to ${CLAUDE}, which can't build yet. Choose ${CODEX} to build with it.`,
    ],
    // Both.
    [
      "ready",
      "ready",
      "codex",
      `Both are ready. New builds use ${CODEX}, unless a project says otherwise.`,
    ],
    [
      "ready",
      "ready",
      "opencode",
      "Both are ready. New builds are still set to opencode, which Goober can't start. Choose one of these two.",
    ],
    // There, and no use yet.
    [
      "missing",
      "too_old",
      "claude",
      "None of them can build yet. What helps is below.",
    ],
    ["shell", "shell", "claude", "Goober couldn't look for your coding tools."],
  ] as const)("%s and %s, with %s chosen", (claude, codex, chosen, words) => {
    expect(answerWords(looks(claude, codex), chosen)).toBe(words);
  });
});

describe.each(RUNNABLE)("%s", (tool) => {
  const other = tool === "claude" ? CODEX : CLAUDE;
  const say = (look: Look, own = false) => nextWords(tool, look, own);

  test("has a next step in every state but one, on two short lines", () => {
    const steps = kinds
      .flatMap((is) => [
        say({ found: FOUND[is] }),
        say({ found: FOUND[is] }, true),
      ])
      .filter((step) => step !== undefined);
    expect(steps).toHaveLength(2 * (kinds.length - 1));
    expect(say({ found: FOUND.ready })).toBeUndefined();
    for (const step of steps) expect(step.length).toBeLessThan(96);
  });

  test("not to have it is no fault", () => {
    const words = `${placeWords(FOUND.missing)}. ${say({ found: FOUND.missing })}`;
    expect(words).toBe(
      "Not found on this Mac. Install it, or say where it is if you have it. Goober looks again when you come back.",
    );
    expect(say({ found: FOUND.missing }, true)).toContain("correct the path");
  });

  test("a wait has a word only once it is long", () => {
    expect(say({})).toBeUndefined();
    expect(say({ slow: true })).toMatch(/^This takes longer than usual/);
  });

  test("names what it is about, and never another one", () => {
    const own = TOOL_NAMES[tool];
    const reasons: CodingRunLive["reason"][] = [
      "not_reported",
      "untracked",
      "silent",
      "stopped",
      "question",
    ];
    const named = [
      ...reasons.map((reason) => runWords(tool, reason)),
      noParkWords(tool),
      ...kinds.map((is) => projectWords(tool, { found: FOUND[is] }, true)),
      projectWords(tool, {}, true),
      projectWords(tool, undefined, true),
    ];
    for (const words of named) expect(words).toContain(own);
    const all = [
      ...named,
      ...kinds.flatMap((is) => [
        say({ found: FOUND[is] }),
        placeWords(FOUND[is]),
        absentWords({ found: FOUND[is] }),
      ]),
    ];
    for (const words of all) expect(words ?? "").not.toContain(other);
  });
});

test("what a run says takes the name from the run", () => {
  expect(runWords("codex", "not_reported")).toBe(
    `${CODEX} hasn't started. Check the terminal.`,
  );
  expect(runWords("claude", "not_reported")).toBe(
    `${CLAUDE} hasn't started. Check the terminal.`,
  );
  expect(runWords("brand-new", "not_reported")).toBe(
    "brand-new hasn't started. Check the terminal.",
  );
  expect(runWords("codex", null)).toBeUndefined();
});

test("why there is no way to park it", () => {
  expect(noParkWords("codex")).toBe(
    `${CODEX} can't be parked, because it doesn't tell Goober what is still running. Close the terminal, then resume it here.`,
  );
});

test("a project whose tool can't build says so, and offers only what is there", () => {
  const look = (is: Found["is"]) => ({ found: FOUND[is] });
  const say = (tool: Runnable, is: Found["is"], others: boolean) =>
    projectWords(tool, look(is), others);
  expect(say("codex", "missing", true)).toBe(
    `${CODEX} isn't on this Mac, so nothing can be built here yet. Choose another one.`,
  );
  expect(say("codex", "missing", false)).toBe(
    `${CODEX} isn't on this Mac, so nothing can be built here yet.`,
  );
  expect(say("codex", "ready", true)).toBe(`${CODEX} 1.2.3 is ready.`);
  expect(kinds.map((is) => absentWords(look(is)))).toEqual([
    undefined,
    "needs an update",
    "needs an update",
    "not found",
    "not checked",
    "not checked",
    "not checked",
  ]);
  // Before the answer nothing is claimed.
  expect(absentWords({})).toBeUndefined();
  expect(absentWords(undefined)).toBe("can't be started");
});
