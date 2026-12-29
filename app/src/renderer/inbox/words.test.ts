import type { Decision, DecisionWriter, InboxItem } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  done,
  headline,
  inShort,
  isByOne,
  KEYS,
  spends,
  tallyOf,
  waiting,
  wroteAll,
} from "./words.ts";

test("how many wait is a sentence", () => {
  const says = (waiting: number, toSee = 0) => headline({ waiting, toSee });
  expect(says(0)).toBe("Nothing is waiting for you");
  expect(says(1)).toBe("One thing is waiting for you");
  expect(says(7)).toBe("Seven things are waiting for you");
  expect(says(10)).toBe("Ten things are waiting for you");
  expect(says(11)).toBe("11 things are waiting for you");
  expect(says(1_200)).toBe("1,200 things are waiting for you");
  // What nobody waits for is never counted as if somebody did.
  expect(says(0, 1)).toBe("One thing to look at");
  expect(says(0, 3)).toBe("Three things to look at");
  expect(says(1, 1)).toBe("One thing is waiting for you, and one to look at");
  expect(says(2, 12)).toBe("Two things are waiting for you, and 12 to look at");
});

test("the top bar has both numbers apart, and none that is zero", () => {
  const of = (kinds: InboxItem["kind"][], open?: number) =>
    inShort(tallyOf(kinds.map((kind) => ({ kind })) as InboxItem[], open));
  expect(of(["run_asks", "run_finished"])).toEqual({
    waiting: "1 waiting",
    toSee: "1 to look at",
  });
  expect(of(["run_finished"])).toEqual({ toSee: "1 to look at" });
  expect(of(["run_asks"])).toEqual({ waiting: "1 waiting" });
  // Those that aren't here come last, where nobody waits for them.
  expect(of(["run_asks"], 1_201).toSee).toBe("1,200 to look at");
});

test("since when it waits can be read out", () => {
  const now = new Date(2026, 4, 20, 15).getTime();
  const before = (minutes: number) => waiting(now - minutes * 60_000, now);
  expect(before(0)).toBe("since just now");
  expect(before(12)).toMatch(/^for 12/);
  expect(before(24 * 60)).toBe("since yesterday");
});

const writer = (agent_id: string): DecisionWriter => ({
  kind: "agent",
  agent_id,
  pairing_id: null,
});
const decision = (asked: string, ...wrote: string[]) =>
  ({
    asked_by: writer(asked),
    answers: wrote.map((id) => ({ written_by: writer(id) })),
  }) as unknown as Decision;

test("each answer has its own writer as soon as they are not all the same", () => {
  expect(isByOne(decision("margo", "margo", "margo"))).toBe(true);
  expect(isByOne(decision("margo", "margo", "finch"))).toBe(false);
  // Another one has written them all, and that is not who asked.
  expect(isByOne(decision("margo", "finch", "finch"))).toBe(false);
  expect(wroteAll(2)).toBe("wrote both answers");
  expect(wroteAll(4)).toBe("wrote all 4 answers");
});

test("the number keys are named, before and after there was time to read", () => {
  expect(KEYS.ready(2)).toBe("Press 1 or 2 to choose.");
  expect(KEYS.ready(4)).toBe("Press 1, 2, 3, or 4 to choose.");
  expect(KEYS.early(2)).toMatch(/^1 and 2 work once/);
});

test("what can cost something has the most of it on the button", () => {
  // Rounded up, because it is said to be the most.
  expect(spends("Go on", 110_916)).toBe("Go on, for $0.12 at most");
  expect(spends("Go on", null)).toBe("Go on, at an unknown price");
});

test("after an answer it says what became of it, and no more than is known", () => {
  const item = (kind: InboxItem["kind"]) => ({ kind }) as InboxItem;
  const says = (kind: InboxItem["kind"], answer: Parameters<typeof done>[1]) =>
    done(item(kind), answer, "Margo");
  expect(says("decision_open", { choose: 2 })).toBe("You chose answer 2.");
  expect(says("burst_asks", "go_on")).toBe("Margo goes on.");
  // The same limit can stop it again.
  expect(says("burst_day_limit", "go_on")).toMatch(/^Goober tries again/);
  expect(says("setup_failed", "run_setup_again")).toBe(
    "The setup is running again.",
  );
});
