import type { Session } from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";

// Only the engine's answers are made up. Everything else is as in the app.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const answers = new Map<string, unknown>();
vi.mock("../shell/engine.ts", async (original) => ({
  ...(await original<typeof import("../shell/engine.ts")>()),
  call: async (method: string) => {
    if (!answers.has(method)) throw new Error(`no answer to ${method}`);
    return answers.get(method);
  },
}));
const sessions = new Map<string, Session>();
vi.mock("../nav/data/workspace.ts", async (original) => ({
  ...(await original<typeof import("../nav/data/workspace.ts")>()),
  readAll: () => sessions,
}));
// What is on the page of a session needs a browser. Here only addresses count.
vi.mock("../threads/open.ts", () => ({}));
vi.mock("../threads/data/threads.ts", () => ({}));
vi.mock("../workarea/open-tab.ts", () => ({}));
const { addressOfProgram, addressOfTab, wishOf } = await import("./address.ts");
const { lastSessionOf } = await import("./last.ts");

const session = (id: string, created_at: number, more: Partial<Session> = {}) =>
  sessions.set(id, {
    id,
    project_id: "p",
    state: "open",
    created_at,
    ...more,
  } as Session);

beforeEach(() => {
  answers.clear();
  sessions.clear();
});

test("what an address wants to have in front", () => {
  const wish = (path: string) => wishOf(path === "" ? [] : path.split("/"));
  expect(wish("")).toBe("as_left");
  expect(wish("threads")).toBe("threads");
  expect(wish("main")).toEqual({ kind: "session", ref: undefined });
  expect(wish("thread/t")).toEqual({ kind: "thread", ref: "t" });
  expect(wish("run/r")).toEqual({ kind: "coding_run", ref: "r" });
  expect(wish("terminal/x")).toEqual({ kind: "terminal", ref: "x" });
  // A session has one plan, and only a document of it can come after that.
  expect(wish("plan")).toEqual({ kind: "plan", ref: undefined });
  expect(wish("plan/x")).toEqual({ kind: "plan", ref: undefined });
  expect(wish("plan/doc")).toEqual({ kind: "plan", ref: undefined });
  expect(wish("plan/doc/d")).toEqual({
    kind: "plan",
    ref: undefined,
    doc: "d",
  });
  // Without saying which one, or with a word that nobody knows.
  expect(wish("thread")).toBe("as_left");
  expect(wish("coding_run/r")).toBe("as_left");
  expect(wish("constructor/x")).toBe("as_left");
});

test("each tab has an address that leads back to it", () => {
  for (const kind of ["thread", "terminal", "coding_run", "file"] as const) {
    const address = addressOfTab("s", { kind, ref: "x" });
    expect(address).toMatch(/^#\/projects\/session\/s\/[a-z]+\/x$/);
    expect(wishOf(address.split("/").slice(4))).toEqual({ kind, ref: "x" });
  }
  expect(addressOfTab("s", { kind: "session", ref: "s" })).toBe(
    "#/projects/session/s",
  );
  expect(addressOfTab("s", { kind: "plan", ref: "s" })).toBe(
    "#/projects/session/s/plan",
  );
  const opened = addressOfTab("s", { kind: "plan", ref: "s" }, "d");
  expect(opened).toBe("#/projects/session/s/plan/doc/d");
  expect(wishOf(opened.split("/").slice(4))).toMatchObject({ doc: "d" });
});

test("a project goes on in the open session that was used last", async () => {
  session("old", 1);
  session("new", 2);
  session("elsewhere", 3, { project_id: "q" });
  session("closed", 4, { state: "closed" });
  answers.set("work_layout.last", { session_id: "old" });
  expect(await lastSessionOf("p")).toBe("old");
  // Nobody goes on in one that was closed since.
  answers.set("work_layout.last", { session_id: "closed" });
  expect(await lastSessionOf("p")).toBe("new");
  // None was ever looked at, or the engine doesn't say.
  answers.set("work_layout.last", { session_id: null });
  expect(await lastSessionOf("p")).toBe("new");
  answers.clear();
  expect(await lastSessionOf("p")).toBe("new");
  expect(await lastSessionOf("empty")).toBeUndefined();
});

test("a program without a tab opens where its project goes on", async () => {
  const to = () => addressOfProgram("terminal", "t", "p");
  answers.set("work_layout.last", { session_id: null });
  answers.set("work_layout.find", { place: null });
  expect(await to()).toBe("#/projects/project/p");
  // One that nobody has looked at yet is good enough.
  session("s", 1);
  expect(await to()).toBe("#/projects/session/s/terminal/t");
  answers.set("work_layout.find", { place: { session: "other" } });
  expect(await to()).toBe("#/projects/session/other/terminal/t");
  answers.set("work_layout.find", { place: { new: "p" } });
  expect(await to()).toBe("#/projects/project/p/new");
  answers.set("work_layout.find", { place: "home" });
  expect(await to()).toBe("#/terminals");
});
