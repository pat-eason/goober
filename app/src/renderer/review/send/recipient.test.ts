import type { CodingRun, ProjectFolder } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { Recipient, Recipients } from "./recipient.ts";

vi.stubGlobal("window", { goober: { onStatus() {} } });

const { holdOn, idOf, recipientsIn } = await import("./recipient.ts");

const folder = { path: { text: "/a" } } as ProjectFolder;

/** One that is at rest since `at`, or that has ended then. */
const run = (id: string, at: number, more: Partial<CodingRun> = {}) =>
  ({
    id,
    tool: "claude",
    folder: { text: "/a/b" },
    state: "done",
    changed_at: at,
    can_resume: true,
    ...more,
  }) as CodingRun;

const ids = (all: Recipients) => all.map(idOf);
const anew = (tool: string | undefined): Recipient => ({
  kind: "new_run",
  tool,
});

test("whoever is there comes first, and a new one only when nobody is", () => {
  const runs = [
    run("old", 1, { state: "ended" }),
    run("here", 2),
    run("now", 3),
    run("elsewhere", 9, { folder: { text: "/ab" } } as Partial<CodingRun>),
  ];
  expect(ids(recipientsIn(runs, folder, "claude"))).toEqual(["now", "here"]);
  const ended = runs.map((it) => ({ ...it, state: "ended" }) as CodingRun);
  expect(ids(recipientsIn(ended, folder, "claude"))).toEqual([
    "now",
    "here",
    "old",
    "new",
  ]);
});

test("nobody takes the place of the one that was there when the page opened", () => {
  const of = (...runs: CodingRun[]) => recipientsIn(runs, folder, "claude");
  const { meant } = holdOn(undefined, of(run("a", 2), run("b", 1)), true);
  expect(meant && idOf(meant)).toBe("a");

  // Another one has just finished, so it would be the first one now.
  const later = holdOn(meant, of(run("a", 2), run("b", 3)), true);
  expect(later.to && idOf(later.to)).toBe("a");
  // The page says what it does by now.
  const works = run("a", 4, { state: "working" });
  expect(holdOn(meant, of(works), true).to).toEqual({
    kind: "run",
    run: works,
  });

  // It is gone, and the user has to say who gets it instead.
  const gone = holdOn(meant, of(run("b", 3)), true);
  expect(gone).toEqual({ to: undefined, meant });
  expect(holdOn(meant, [anew("claude")], true).to).toBeUndefined();
  // And the same for a new one, when somebody starts one meanwhile.
  expect(holdOn(anew("claude"), of(run("b", 3)), true).to).toBeUndefined();
});

test("nobody is meant before it is known who there is", () => {
  const none = holdOn(undefined, [anew("claude")], false);
  expect(none).toEqual({ to: undefined, meant: undefined });
});

test("a new one is of the tool that was named first", () => {
  const unknown = holdOn(undefined, [anew(undefined)], true);
  expect(unknown.to).toEqual(anew(undefined));
  const known = holdOn(unknown.meant, [anew("claude")], true);
  expect(known).toEqual({ to: anew("claude"), meant: anew("claude") });
  const other = holdOn(known.meant, [anew("codex")], true);
  expect(other.to).toEqual(anew("claude"));
  // Or of the engine's choice, for as long as nobody knows.
  expect(holdOn(known.meant, [anew(undefined)], true).to).toEqual(
    anew("claude"),
  );
});
