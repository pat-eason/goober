import type { Terminal } from "@goober/protocol";
import { beforeAll, expect, test, vi } from "vitest";
import type { noteOn as NoteOn, untyped as Untyped } from "./words.ts";

let noteOn: typeof NoteOn;
let untyped: typeof Untyped;
beforeAll(async () => {
  // The sentences of the app come with its link to the engine.
  vi.stubGlobal("window", { goober: { onStatus: () => {} } });
  ({ noteOn, untyped } = await import("./words.ts"));
});

const terminal = (change: Partial<Terminal> = {}): Terminal => ({
  id: "t",
  project_id: null,
  coding_run_id: null,
  owner: "shell",
  cwd: { text: "/" },
  name: null,
  number: 1,
  state: "running",
  exit_code: null,
  created_at: 0,
  screen: { cols: 80, rows: 24, finishing: false, activity: null, title: null },
  ...change,
});

test("a terminal that runs says nothing", () => {
  expect(noteOn({ is: "opening" }, terminal(), false)).toBeUndefined();
  expect(noteOn({ is: "live" }, terminal(), false)).toBeUndefined();
});

test("finished but paused: says so, and offers the rest", () => {
  const note = noteOn({ is: "live" }, terminal(), true);
  expect(note?.text).toMatch(/has finished.*paused/);
  expect(note?.offer).toBe("resume");
});

test.each([
  [terminal({ state: "exited", exit_code: 0 }), "Ended."],
  [
    terminal({ state: "exited", exit_code: 127 }),
    "Ended with exit status 127.",
  ],
  [terminal({ state: "exited" }), "Ended by a signal."],
  // The event that says how comes a moment later.
  [terminal(), "Ended."],
  [undefined, "Ended."],
])("says how a program ended: %#", (terminal, text) => {
  const note = noteOn({ is: "finished" }, terminal, false);
  expect(note).toEqual({ text, over: true });
});

test("one that was lost with its engine says that, whatever the view knows", () => {
  const lost = terminal({ state: "lost", screen: null });
  for (const view of [
    { is: "lost" },
    { is: "refused", code: "terminal_not_found" },
  ] as const)
    expect(noteOn(view, lost, false)).toEqual({
      text: "Goober's engine stopped, and what ran here ended with it.",
      over: true,
    });
});

test("one that ended with its engine does not say that it failed", () => {
  // The engine ends a shell when it is told to stop, and then this is what the
  // shell says.
  const note = noteOn(
    { is: "refused", code: "terminal_not_found" },
    terminal({ state: "exited", exit_code: 1, screen: null }),
    false,
  );
  expect(note).toEqual({
    text: "What ran here has ended, and its screen is gone.",
    over: true,
  });
});

test("what can be tried again offers it", () => {
  const of = (code: string) =>
    noteOn({ is: "refused", code }, terminal(), false);
  expect(of("terminal_in_use")).toMatchObject({
    text: expect.stringContaining("another window"),
    offer: "retry",
  });
  expect(of("no_stream")?.offer).toBe("retry");
  expect(of("something_new")).toMatchObject({
    text: expect.stringContaining("something_new"),
    offer: "retry",
  });
  expect(of("terminal_not_found")?.offer).toBeUndefined();
  // Without a connection there is nothing to press: it goes on by itself.
  expect(noteOn({ is: "lost" }, terminal(), false)?.offer).toBeUndefined();
});

test("what was not typed is said once, and not when the pane says it", () => {
  expect(untyped("input_stalled")).toMatch(/isn't reading/);
  expect(untyped("connection_lost")).toMatch(/^Not typed\. /);
  expect(untyped("terminal_ended")).toBeUndefined();
});
