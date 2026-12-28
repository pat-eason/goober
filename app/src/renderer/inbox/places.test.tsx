import type { InboxItem, InboxKind } from "@goober/protocol";
import { expect, test, vi } from "vitest";

const went: string[] = [];
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
vi.stubGlobal("location", { hash: "" });
vi.mock("../search/go.ts", () => ({ openMessage() {} }));
vi.mock("../session/address.ts", () => ({
  wayToProgram: async (_kind: string, run: string, project: string) => () =>
    went.push(`${run} of ${project}`),
}));
vi.mock(import("../nav/places.ts"), async (original) => ({
  ...(await original()),
  goTo: (address: string) => void went.push(address),
}));
const { answeredIn, wayTo } = await import("./places.ts");

interface Case {
  detail: string;
  /** What it says there. */
  is?: object;
  open: InboxItem["open"]["place"];
  about?: object;
  /** Where Command and U leads. Undefined is Home, with the item open. */
  next?: object;
  /** Where its own button leads. Undefined is nowhere else. */
  there?: string;
}

const CHAT = { session_id: "a-session" };
const RUN = { run_id: "a-run" };
const inRun = {
  next: { kind: "coding_run", ref: "a-run", project: "a-project" },
  there: "a-run of a-project",
};
const inChat = {
  next: { kind: "session", ref: "a-session", session: "a-session" },
  there: "#/projects/session/a-session/main",
};

/** As the engine makes them. A new kind doesn't compile without a place here. */
const CASES: Record<InboxKind, Case> = {
  run_asks: { detail: "question", open: "run", about: RUN, ...inRun },
  burst_asks: { detail: "spending", open: "chat", about: CHAT, ...inChat },
  // The way out is a higher limit. To try again after that is in the chat.
  burst_day_limit: {
    detail: "spending",
    open: "limits",
    about: CHAT,
    ...inChat,
    there: "#/settings/limits/limits.daily_stop",
  },
  plan_used_up: { detail: "spending", open: "chat", about: CHAT, ...inChat },
  burst_held: { detail: "spending", open: "chat", about: CHAT, ...inChat },
  setup_failed: {
    detail: "setup",
    open: "project",
    there: "#/projects/project/a-project/page",
  },
  folder_missing: {
    detail: "folder",
    open: "project",
    there: "#/projects/project/a-project/page",
  },
  day_limit: {
    detail: "day",
    open: "limits",
    there: "#/settings/limits/limits.daily_stop",
  },
  // It was written into a plan, and no message asks it.
  decision_open: {
    detail: "decision",
    is: { id: "a-decision", message_id: null, plan_session_id: "a-session" },
    open: "decision",
    about: CHAT,
    there: "#/projects/session/a-session/plan",
  },
  tasks_suggested: {
    detail: "tasks",
    open: "plan",
    about: CHAT,
    next: { kind: "plan", ref: "a-session", session: "a-session" },
    there: "#/projects/session/a-session/plan",
  },
  run_failed: { detail: "run", open: "run", about: RUN, ...inRun },
  run_cut_off: { detail: "run", open: "run", about: RUN, ...inRun },
  run_finished: { detail: "run", open: "run", about: RUN, ...inRun },
  request: { detail: "request", open: "request" },
};

const made = ({ detail, is = {}, open, about }: Case) =>
  ({
    project_id: "a-project",
    about: { session_id: null, thread_id: null, run_id: null, ...about },
    detail: { [detail]: is },
    open: { place: open, label: "Go there" },
  }) as unknown as InboxItem;

test("next_reaches_what_is_counted: every kind has a place where it is answered", async () => {
  for (const [kind, each] of Object.entries(CASES)) {
    const item = made(each);
    expect(answeredIn(item), kind).toEqual(each.next);
    went.length = 0;
    await wayTo(item)?.go();
    expect(went, kind).toEqual(each.there === undefined ? [] : [each.there]);
  }
});

test("the limit of a plan is not the one in dollars", async () => {
  const held = made(CASES.burst_day_limit);
  const spending = { plan_today: { requests: 300, limit: 300 } };
  went.length = 0;
  await wayTo({ ...held, detail: { spending } } as InboxItem)?.go();
  expect(went).toEqual(["#/settings/limits/limits.plan.daily_requests"]);
});

test("agents that are held in a thread are answered in that thread", () => {
  const thread = { ...CHAT, thread_id: "a-thread" };
  const held = made({ ...CASES.burst_asks, about: thread });
  expect(answeredIn(held)).toEqual({
    kind: "thread",
    ref: "a-thread",
    session: "a-session",
  });
});
