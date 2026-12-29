// What the open item says about what the engine sends. What a click or a key does
// is in e2e/inbox.spec.ts.

import type {
  Decision,
  DecisionWriter,
  InboxAnswer,
  InboxItem,
  StoredText,
} from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import type { List } from "./view.ts";

vi.stubGlobal("window", { goober: { onStatus: () => {} } });
vi.stubGlobal("location", { hash: "" });
// Ways to a conversation lead by what keeps the text that is typed there.
vi.mock("../search/go.ts", () => ({ openMessage() {} }));
vi.mock("../session/address.ts", () => ({ wayToProgram() {} }));
vi.mock(import("../nav/data/workspace.ts"), async (original) => {
  const agents = ["Margo", "Finch"].map((name) => {
    const text = (text: string) => ({ text, needs_marking: false });
    const id = name.toLowerCase();
    return [id, { id, name: text(name), handle: text(id) }] as const;
  });
  const all = { agents: new Map(agents) } as Record<string, unknown>;
  const none = new Map();
  return {
    ...(await original()),
    useAll: ((kind: string) => all[kind] ?? none) as never,
    useOne: (() => undefined) as never,
  };
});
const { learnRun } = await import("../workarea/data/runs.ts");
const { OpenItem } = await import("./item.tsx");
const { gistOf } = await import("./line.tsx");
const { isQuiet } = await import("./words.ts");

const list = { turn: 0, now: undefined, goOn() {} } as unknown as List;
const show = (item: InboxItem, isOver = false) =>
  renderToStaticMarkup(
    <OpenItem item={item} isOver={isOver} list={list} time={2_000} />,
  );
/** What somebody reads. */
const textOf = (html: string): string =>
  html
    .replace(/<(p|li|h\d|ul|ol|div|button|blockquote)\b[^>]*>/g, "\n")
    .replace(/<[^>]+>/g, "")
    // They keep the letters of a name together.
    .replace(/[\u2068\u2069]/g, "")
    .replaceAll("&#x27;", "'")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&");

const NOTHING = {
  workspace_id: null,
  session_id: null,
  thread_id: null,
  burst_id: null,
  agent_id: null,
  run_id: null,
  terminal_id: null,
  tool: null,
  decision_id: null,
};
const made = (change: Partial<InboxItem>): InboxItem => ({
  id: "an-item",
  version: "1",
  kind: "decision_open",
  class: 3,
  title: "A decision waits for you",
  waits: "It stays open until you choose.",
  since: 1_000,
  project_id: null,
  count: null,
  later: null,
  about: NOTHING,
  names: { project: null, session: null, thread: null, agent: null },
  note: null,
  detail: { run: { question_lost: false } },
  context: [],
  answers: [],
  open: { place: "decision", label: "Open decision" },
  can_wait: "time",
  ...change,
});
const text = (text: string): StoredText => ({ text });
const by = (kind: DecisionWriter["kind"], agent_id: string | null = null) => ({
  kind,
  agent_id,
  pairing_id: null,
});
const margo = by("agent", "margo");

interface Written {
  text: string;
  by?: DecisionWriter;
  idea?: string;
}
function decided(answers: Written[], change: Partial<Decision> = {}) {
  const decision = {
    question: text("Which color?"),
    asked_by: margo,
    session_id: "a-session",
    answers: answers.map(({ text: of, by = margo, idea = null }, at) => ({
      position: at + 1,
      text: text(of),
      written_by: by,
      named_agent_id: idea,
    })),
    opinion: null,
    ...change,
  } as unknown as Decision;
  const { session_id } = decision;
  return made({
    about: { ...NOTHING, session_id },
    detail: { decision },
    answers: answers.map((_, at) => ({
      answer: { choose: at + 1 },
      label: `Choose answer ${at + 1}`,
      does: "Makes this your decision.",
    })),
  });
}
const TWO = [{ text: "Red" }, { text: "Blue" }];

describe("a decision", () => {
  test("each answer has a button, and none looks better than another", () => {
    const opinion = { take: 2, why: text("blue is calm") };
    const html = show(decided(TWO, { opinion }));
    const answer = /<button[^>]*data-answer[^>]*class="([^"]*)"[^>]*>/g;
    const buttons = [...html.matchAll(answer)];
    expect(buttons).toHaveLength(2);
    expect(new Set(buttons.map(([, look]) => look)).size).toBe(1);
    expect(html).not.toContain("button-main");
    expect(html).not.toContain("autofocus");
    // What whoever asked would take is said after all of the answers.
    const read = textOf(html);
    expect(read).toMatch(/Margo would take answer 2, because:\s+blue is calm/);
    expect(read.indexOf("would take")).toBeGreaterThan(read.indexOf("Blue"));
  });

  test("whose idea it is said to be is a claim, and has no picture", () => {
    const html = show(
      decided([{ text: "Red" }, { text: "Blue", idea: "finch" }]),
    );
    expect(textOf(html)).toContain("Margo says it is Finch's idea");
    expect(html).not.toContain("avatar");
    const mixed = [
      { text: "Red" },
      { text: "Blue", by: by("assistant"), idea: "finch" },
    ];
    const read = textOf(show(decided(mixed)));
    expect(read).toContain("Written by Margo");
    expect(read).toContain(
      "Written by Goober's assistant, who says it is Finch's idea",
    );
    expect(read).not.toContain("wrote both");
  });

  test("it says that nobody goes on by itself, where somebody could", () => {
    const says = "They go on when you write to them.";
    expect(textOf(show(decided(TWO)))).toContain(says);
    const alone = decided(TWO, { session_id: null });
    expect(textOf(show(alone))).not.toContain(says);
    expect(textOf(show(alone))).toContain("in no session");
    // It has a session, and what was said in it goes on nowhere.
    const gone = textOf(show({ ...decided(TWO), about: NOTHING }));
    expect(gone).not.toContain(says);
    expect(gone).toContain("in a thread that you let go");
    // As long as its session is on its way, nothing is said of it.
    expect(textOf(show(decided(TWO)))).toContain("wrote both answers.");
  });

  test("a fifth answer is like the others, and it says that it is yours", () => {
    const four = ["Red", "Blue", "Green", "Grey"].map((text) => ({ text }));
    const user = by("user");
    const html = show(decided([...four, { text: "No color", by: user }]));
    expect(html.match(/<button[^>]*data-answer/g)).toHaveLength(5);
    const read = textOf(html);
    expect(read).toMatch(/5\s+No color\s+Written by you\s+Choose answer 5/);
    expect(read).toMatch(/4\s+Grey\s+Written by Margo\s+Choose answer 4/);
    expect(read).toContain("1, 2, 3, 4, and 5 work once");
  });

  test("the words of others are text, with nothing hidden in it", () => {
    const html = show(
      decided([
        { text: "Red https://example.com/a <b>now</b>" },
        { text: "Blue\u202Eder\u200B" },
      ]),
    );
    expect(html).not.toMatch(/<a\b/);
    expect(html).toContain("&lt;b&gt;now&lt;/b&gt;");
    expect(html).not.toMatch(/[\u202E\u200B]/);
  });

  test("one that is over has no button for an answer", () => {
    const html = show(decided(TWO), true);
    expect(html).not.toContain("data-answer");
    expect(html).not.toContain("waiting-keys");
    expect(textOf(html)).toContain("This doesn't wait any more.");
  });
});

const offer = (answer: InboxAnswer, label: string) => ({
  answer,
  label,
  does: `${label} does this.`,
});

test("a coding tool's question has a way to its terminal and no answer", () => {
  const item = made({
    kind: "run_asks",
    class: 1,
    title: "A coding agent waits for your answer",
    about: { ...NOTHING, run_id: "a-run", tool: "claude" },
    project_id: "a-project",
    detail: {
      question: {
        question: { text: "rm -rf build", about: "command" },
        last_step: null,
      },
    } as InboxItem["detail"],
    open: { place: "run", label: "Open terminal" },
  });
  const html = show({ ...item, can_wait: null });
  expect(html).not.toContain("data-answer");
  expect([...html.matchAll(/<button/g)]).toHaveLength(1);
  const read = textOf(html);
  expect(read).toContain("Open terminal");
  expect(read).toContain("Goober never answers this for you.");
  expect(read).toMatch(/wants to run this command.*\n+rm -rf build/);
  // That it waits is said by where it is, and once is enough.
  expect(read).not.toMatch(/waits for your answer|has stopped/);
});

test("a tool that is over is told apart from others by what it said last", () => {
  let seq = 0;
  const over = (id: string, last_title: string | null) => {
    const value = { id, tool: "claude", state: "ended", terminal_id: null };
    learnRun({ value: { ...value, last_title }, seq: ++seq } as never);
    return made({
      kind: "run_finished",
      class: 3,
      title: "A coding agent is finished",
      about: { ...NOTHING, run_id: id, tool: "claude" },
      project_id: "a-project",
      detail: {} as InboxItem["detail"],
      open: { place: "run", label: "Open terminal" },
    });
  };
  const heading = (item: InboxItem) =>
    textOf(show({ ...item, can_wait: null }))
      .trim()
      .split("\n")[0];
  // It comes from the output of a program, so nothing in it is hidden.
  expect(heading(over("one", "Round \u202efees"))).toContain(
    "is finished: \u201cRound <U+202E>fees\u201d",
  );
  for (const nothing of [null, "", "  "])
    expect(heading(over("one", nothing))).not.toContain(":");
  // The line in the list says it too, before the session that it runs in.
  const item = over("three", "Page 2");
  item.names.session = "Fees";
  expect(gistOf(item, "Page 2")).toBe("Page 2");
  expect(gistOf(item, undefined)).toBe("Fees");
});

test("one answer alone is the main button, and it says what it runs", () => {
  const item = made({
    kind: "setup_failed",
    class: 2,
    project_id: "a-project",
    detail: {
      setup: { command: "pnpm install", copy_files: [".env"], failure: null },
    },
    answers: [offer("run_setup_again", "Run setup again")],
    open: { place: "project", label: "Open project" },
  });
  const html = show(item);
  expect([...html.matchAll(/button-main/g)]).toHaveLength(1);
  expect(html).toMatch(/data-answer="run_setup_again"[^>]*button-main/);
  const read = textOf(html);
  expect(read).toMatch(/copied first\s+\.env/);
  expect(read).toMatch(/Then this command runs\s+pnpm install/);
});

test("everything can be put off but what ends by itself", () => {
  const expires_at = 60_000;
  const request = made({
    kind: "request",
    detail: { request: { from: null, expires_at } } as InboxItem["detail"],
    open: { place: "request", label: "Open request" },
    can_wait: null,
  });
  expect(show(request)).not.toContain("data-later");
  expect(textOf(show(request))).toContain("It ends at");
  expect(show(decided(TWO))).toContain("data-later");
  // Nothing can be put off that doesn't wait any more.
  expect(show(decided(TWO), true)).not.toContain("data-later");
});

test("only what somebody waits for is amber", () => {
  const amber = (kind: InboxItem["kind"]) => !isQuiet(made({ kind }));
  for (const kind of [
    "run_finished",
    "run_failed",
    "run_cut_off",
    "tasks_suggested",
  ] as const)
    expect([kind, amber(kind)]).toEqual([kind, false]);
  for (const kind of ["run_asks", "burst_asks", "decision_open"] as const)
    expect([kind, amber(kind)]).toEqual([kind, true]);
});
