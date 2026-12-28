import type { CodingRun, Place, Project, Session } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { ProjectBranch } from "../nav/data/arrange.ts";

vi.stubGlobal("window", { goober: { onStatus() {}, subscribe() {} } });
const { arrange, longestWaiting } = await import("./data.ts");
const { runWords, sumWords } = await import("./words.ts");

const MINUTE = 60_000;

const branch = (project: string, ...sessions: string[]): ProjectBranch => ({
  project: { id: project } as Project,
  sessions: sessions.map((id) => ({ id }) as Session),
});
const program = (id: string, project: string | null) => ({
  kind: "terminal" as const,
  id,
  project,
  run: undefined,
});

test("each is in its session, in the order of the sidebar, and none is left out", () => {
  const where: Record<string, Place | null> = {
    a: { session: "two" },
    b: { new: "shop" },
    c: { session: "one" },
    // In a session that isn't open any more, and one that nobody knows of yet.
    d: { session: "gone" },
    h: "home",
  };
  const all = ["d", "c", "e", "b", "a"].map((id) => program(id, "shop"));
  const { home, projects, hidden } = arrange(
    [
      ...all,
      program("z", "other"),
      program("h", null),
      program("x", "in an archived channel"),
    ],
    [branch("empty"), branch("shop", "one", "two"), branch("other")],
    ({ id }) => where[id],
  );
  const told = projects.map(({ project, sessions }) => [
    project.id,
    sessions.map(({ session, programs }) => [
      session?.id,
      programs.map(({ id }) => id).join(""),
    ]),
  ]);
  expect(told).toEqual([
    [
      "shop",
      [
        [undefined, "bde"],
        ["one", "c"],
        ["two", "a"],
      ],
    ],
    ["other", [[undefined, "z"]]],
  ]);
  expect(home.map(({ id }) => id)).toEqual(["h"]);
  expect(hidden.map(({ id }) => id)).toEqual(["x"]);
});

test("a tool says what it does and since when", () => {
  const run = (state: string) =>
    ({ state, changed_at: 0 }) as unknown as CodingRun;
  const say = (state: string, mark?: Parameters<typeof runWords>[1]) =>
    runWords(run(state), mark, 6 * MINUTE);
  expect(say("working")).toBe("At work, 6 min");
  expect(say("done")).toBe("Done, 6 min");
  expect(say("lost")).toBe("Can go on, 6 min");
  expect(runWords(run("working"), undefined, 1_000)).toBe("At work");
  expect(say("from_the_future")).toBe("No report from the tool, 6 min");
  const waiting = { waiting: { why: "run_asks" } } as unknown as Parameters<
    typeof runWords
  >[1];
  // The mark and the words are never two stories.
  expect(say("working", waiting)).toBe("Asking you something, 6 min");
});

test("above them is how many need the user", () => {
  const sum = (...states: Parameters<typeof sumWords>[0]) =>
    sumWords(states).replaceAll("\u00a0", " ");
  expect(sum("working", "needs_you", "done", "starting")).toBe(
    "1 asking you something, 1 done, 2 at work.",
  );
  expect(sum("needs_you")).toBe("1 asking you something.");
  expect(sumWords(["idle"])).toBe("No coding tool is at work.");
});

test("of the tools that ask, the one that waits longest is first", () => {
  const tool = (id: string, state: string, changed_at: number) => ({
    kind: "coding_run" as const,
    id,
    project: "shop",
    run: { id, state, changed_at } as CodingRun,
  });
  const all = [
    tool("a", "working", 1),
    tool("b", "needs_you", 9),
    program("c", "shop"),
    tool("d", "needs_you", 4),
    tool("e", "done", 2),
  ];
  expect(longestWaiting(all).map(({ id }) => id)).toEqual(["d", "b"]);
});
