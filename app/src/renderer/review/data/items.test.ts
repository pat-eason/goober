import type {
  ReviewComment,
  ReviewList,
  ReviewPlace,
  ReviewSend,
} from "@goober/protocol";
import { expect, test } from "vitest";
import { rowsOfHunks, rowsOfText } from "../../files/data/lines.ts";
import {
  type Item,
  isDraft,
  itemsOf,
  linesNow,
  placeIn,
  withSend,
} from "./items.ts";
import type { Writing } from "./pad.ts";

const at = (line: number, more: Partial<ReviewPlace> = {}): ReviewPlace => ({
  path: "a.ts",
  side: "new",
  start_line: line,
  end_line: line,
  ...more,
});

const comment = (
  id: string,
  place: ReviewPlace,
  more: Partial<ReviewComment> = {},
): ReviewComment => ({
  id,
  client_id: `client-${id}`,
  state: "draft",
  place,
  quote: "text",
  body: id,
  lines: "current",
  send_id: null,
  revision: 1,
  created_at: 0,
  changed_at: 0,
  ...more,
});

const writing = (
  place: ReviewPlace,
  text: string,
  more: Partial<Writing> = {},
): Writing => ({
  key: "client-new",
  folder: "folder",
  place,
  quote: "text",
  text,
  client: "client-new",
  stored: undefined,
  hasOlder: false,
  isOpen: true,
  times: 1,
  problem: undefined,
  ...more,
});

const keys = (items: readonly Item[]) => items.map(({ key }) => key);

test("what is being written stands where it belongs, and once", () => {
  const before = comment("before", at(1));
  const after = comment("after", at(9));
  const half = writing(at(5), "Half a");
  const items = itemsOf([before, after], [half]);
  expect(keys(items)).toEqual(["client-before", "client-new", "client-after"]);

  // The engine has it meanwhile, and the field is the same one.
  const stored = comment("new", at(5), {
    body: "Half",
    client_id: half.client,
  });
  for (const it of [half, { ...half, stored }])
    expect(keys(itemsOf([before, stored, after], [it]))).toEqual(keys(items));
  // And when nobody writes any more.
  expect(keys(itemsOf([before, stored, after], []))).toEqual(keys(items));
});

test("one that another window has changed is not taken for what is written here", () => {
  const theirs = comment("one", at(5), { client_id: "client-new" });
  const mine = writing(at(5), "Mine", { client: "client-other" });
  const items = itemsOf([theirs], [mine]);
  expect(items.map(({ key, comment }) => [key, comment?.id])).toEqual([
    ["one", "one"],
    ["client-new", undefined],
  ]);
});

test("only what has a text and was not sent counts as one to send", () => {
  const drafts = (comments: ReviewComment[], writings: Writing[] = []) =>
    itemsOf(comments, writings).filter(isDraft).length;
  expect(drafts([comment("one", at(1))])).toBe(1);
  for (const state of ["queued", "sent", "answered", "done"] as const)
    expect(drafts([comment("one", at(1), { state })])).toBe(0);
  expect(drafts([], [writing(at(1), "")])).toBe(0);
  expect(drafts([], [writing(at(1), " \n")])).toBe(0);
  expect(drafts([], [writing(at(1), "x")])).toBe(1);
  const stored = comment("one", at(1), { body: "x" });
  expect(drafts([stored], [writing(at(1), "x", { stored })])).toBe(1);
  expect(drafts([stored], [writing(at(1), "", { stored })])).toBe(0);
});

/** 0 part | 1: 10 | 2: -11 | 3: +11 | 4: 12 */
const change = {
  rows: rowsOfHunks([
    {
      old_start: 10,
      old_lines: 3,
      new_start: 10,
      new_lines: 3,
      section: "",
      parts: [
        { kind: "context", text: "ten\n" },
        { kind: "removed", text: "old 11\n" },
        { kind: "added", text: "new 11\n" },
        { kind: "context", text: "twelve\n" },
      ],
    },
  ]),
  compare: "uncommitted",
} as const;
const whole = { rows: rowsOfText("a\nb\nc\n"), compare: undefined };

const place = (shown: Parameters<typeof placeIn>[0], it: ReviewComment) =>
  placeIn(shown, itemsOf([it], [])[0] as Item);

test("a comment is below its last line, and says which ones it means", () => {
  const two = comment("two", at(11, { end_line: 12 }));
  expect(place(change, two)).toEqual({ after: 4, about: [3, 4] });
  const old = at(11, { side: "old", compare: "uncommitted" });
  expect(place(change, comment("old", old))).toEqual({
    after: 2,
    about: [2, 2],
  });
  // It is not among these. The nearest line above it is.
  expect(place(change, comment("later", at(40)))).toEqual({
    after: 4,
    about: undefined,
  });
});

test("one whose lines have changed stays there and means none of them", () => {
  for (const lines of ["changed", "file_missing"] as const)
    expect(place(whole, comment("b", at(2), { lines }))).toEqual({
      after: 1,
      about: undefined,
    });
  // Nobody could look, so nobody can say that.
  const unknown = comment("b", at(2), { lines: "unknown" });
  expect(place(whole, unknown)).toEqual({ after: 1, about: [1, 1] });
});

test("a line that was removed from one commit is no line of another one", () => {
  const old = at(11, { side: "old", compare: "since_base" });
  expect(place(change, comment("old", old))).toEqual({
    after: 3,
    about: undefined,
  });
  expect(linesNow(change, old)).toBeUndefined();
});

test("what was sent, cancelled or given back says so at once", () => {
  const send = (state: ReviewSend["state"]): ReviewSend => ({
    id: "s",
    workspace_id: "w",
    source: "comments",
    state,
    via: "argv",
    run_id: null,
    plan_session_id: null,
    reason: null,
    note: null,
    thread: null,
    created_at: 0,
    sent_at: null,
  });
  const states = ({ comments }: ReviewList) => comments.map((it) => it.state);
  const comments = [
    comment("a", at(1)),
    comment("b", at(2)),
    comment("left out", at(3)),
    comment("before", at(4), { state: "answered", send_id: "other" }),
  ];
  const both = new Set(["a", "b"]);
  const queued = withSend({ comments, sends: [] }, send("queued"), both);
  expect(states(queued)).toEqual(["queued", "queued", "draft", "answered"]);
  expect(queued.comments[0]?.send_id).toBe("s");

  const nobody = new Set<string>();
  const sent = withSend(queued, send("sent"), nobody);
  expect(states(sent)).toEqual(["sent", "sent", "draft", "answered"]);
  expect(sent.sends).toEqual([send("sent")]);
  const back = ["draft", "draft", "draft", "answered"];
  for (const before of [queued, sent])
    expect(states(withSend(before, send("cancelled"), nobody))).toEqual(back);

  // The engine has said more meanwhile.
  const [a] = sent.comments;
  const done: ReviewList = {
    comments: [{ ...(a as ReviewComment), state: "answered" }],
    sends: sent.sends,
  };
  expect(states(withSend(done, send("sent"), both))).toEqual(["answered"]);
  expect(states(withSend(sent, send("queued"), both))).toEqual(states(sent));
});

test("what the lines of a comment say now", () => {
  expect(linesNow(whole, at(2, { end_line: 3 }))).toMatchObject({
    start: 2,
    end: 3,
    quote: "b\nc",
  });
  expect(linesNow(change, at(11))).toMatchObject({ quote: "new 11" });
  // Not all of them are there.
  expect(linesNow(whole, at(3, { end_line: 4 }))).toBeUndefined();
  expect(linesNow(change, at(40))).toBeUndefined();
});
