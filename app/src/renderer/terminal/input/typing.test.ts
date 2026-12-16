import { expect, test } from "vitest";
import { Typing } from "./typing.ts";

const settled = () => new Promise((resolve) => setImmediate(resolve));

/** A program that has read a request when `read` is called. */
function setUp() {
  const sent: string[] = [];
  const errors: unknown[] = [];
  let answer: { read: () => void; fail: (error: Error) => void } | undefined;
  const typing = new Typing(
    (data) =>
      new Promise<void>((resolve, reject) => {
        sent.push(data);
        answer = { read: resolve, fail: reject };
      }),
    (error) => errors.push(error),
  );
  return {
    typing,
    sent,
    errors,
    read: async () => {
      answer?.read();
      await settled();
    },
    fail: async () => {
      answer?.fail(new Error("stalled"));
      await settled();
    },
  };
}

test("keys go out at once, in order, and one request at a time", async () => {
  const { typing, sent, read } = setUp();
  typing.send("a");
  typing.send("b");
  typing.send("c");
  expect(sent).toEqual(["a"]);
  await read();
  expect(sent).toEqual(["a", "bc"]);
  await read();
  typing.send("d");
  expect(sent).toEqual(["a", "bc", "d"]);
});

test("a long text goes in pieces that each fit", async () => {
  const { typing, sent, read } = setUp();
  const text = `x${"\u{1f600}".repeat(100_000)}`;
  typing.send(text);
  while (sent.join("").length < text.length) await read();
  expect(sent.join("")).toBe(text);
  for (const piece of sent) {
    expect(Buffer.byteLength(piece)).toBeLessThan(1024 * 1024);
    expect(piece.isWellFormed()).toBe(true);
  }
});

test("after a failure the rest is not sent, and later keys are", async () => {
  const { typing, sent, errors, fail } = setUp();
  typing.send("first");
  typing.send(" second\r");
  await fail();
  expect(errors).toHaveLength(1);
  expect(sent).toEqual(["first"]);
  typing.send("k");
  expect(sent).toEqual(["first", "k"]);
});

test("half a character is no text that could be sent", () => {
  const { typing, sent } = setUp();
  typing.send("a\ud83d");
  expect(sent).toEqual(["a\u{fffd}"]);
});
