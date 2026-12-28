// What the engine answers, made up, for the tests of this folder. No screen has it.

import type {
  CodingRun,
  HandoffOpen,
  HandoffPreview,
  HandoffSend,
  HandoffTask,
  OpenTool,
  ReviewSend,
} from "@goober/protocol";
import type { Shelf } from "./briefs.ts";

export const preview = (change: Partial<HandoffPreview> = {}) =>
  ({
    preview_id: "p1",
    expires_in_ms: 30 * 60_000,
    project_id: "p",
    session_id: "s",
    thread_id: null,
    text: "Build it.",
    size: 9,
    limit: 65_536,
    written_out: [],
    document: null,
    tool: { id: "claude", title: "claude", version: "2.1.0" },
    folder: {
      id: "w",
      repository_id: null,
      name: { text: "shop" },
      path: "/work/shop",
      branch: "main",
    },
    placement: "project",
    separate: null,
    running: null,
    open: null,
    tasks: [],
    tasks_left_out: [],
    outside_scope: { other_sessions: 0, no_session: 0 },
    decisions: { decided: [], open: [], left_out: 0 },
    decisions_left_out: { decided: [], open: [], left_out: 0 },
    notes: [],
    ...change,
  }) satisfies HandoffPreview;

/** What the page needs of a build. */
export const build = (id: string, change: Partial<CodingRun> = {}): CodingRun =>
  ({
    id,
    project_id: "p",
    session_id: "s",
    tool: "claude",
    created_at: 1,
    ...change,
  }) as CodingRun;

/** One that is open in the folder. */
export const openTool = (
  id: string,
  change: Partial<OpenTool> = {},
): OpenTool => ({
  run: build(id),
  can_send: true,
  how: "now",
  reason: null,
  by_hand: null,
  begins: false,
  is_one_of_several: false,
  ...change,
});

/** What was sent to it. */
export const sent = (
  id: string,
  state: ReviewSend["state"] = "sent",
  change: Partial<ReviewSend> = {},
): HandoffSend => ({
  send: {
    id,
    source: "handoff",
    state,
    reason: null,
    created_at: 5,
    sent_at: state === "sent" ? 7 : null,
    ...change,
  } as ReviewSend,
  run: build("r"),
  text: state === "queued" ? "Build it." : null,
  plan_changed: false,
});

export const task = (
  number: number,
  text: string,
  revision = 1,
): HandoffTask => ({
  task_id: `t${number}`,
  number,
  revision,
  title: { text },
});

export const question = (
  number: number,
  words: string,
  revision = 1,
): HandoffOpen =>
  ({ id: `d${number}`, number, revision, question: words }) as HandoffOpen;

/** Fails as the engine does. */
export const refused = (code: string) =>
  Promise.reject(Object.assign(new Error(code), { code }));

export class Shelves implements Shelf {
  readonly all = new Map<string, string>();
  get length() {
    return this.all.size;
  }
  key = (at: number) => [...this.all.keys()][at] ?? null;
  getItem = (key: string) => this.all.get(key) ?? null;
  setItem = (key: string, text: string) => {
    this.all.set(key, text);
  };
  removeItem = (key: string) => {
    this.all.delete(key);
  };
}
