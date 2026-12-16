import { expect, test } from "vitest";
import {
  decodeJson,
  encodeCredit,
  encodeFrame,
  encodeJson,
  FrameDecoder,
  FrameError,
} from "./frames.ts";

test("frames are the same however the stream is cut up", () => {
  const stream = Buffer.concat([
    encodeJson({ id: 1 }),
    encodeFrame("control", Buffer.alloc(0)),
    encodeJson({ text: "ä".repeat(300) }),
  ]);
  for (const size of [1, 2, 4, 5, 6, 7, 64, stream.length]) {
    const decoder = new FrameDecoder("control");
    const lengths: number[] = [];
    for (let at = 0; at < stream.length; at += size) {
      decoder.feed(stream.subarray(at, at + size));
      for (let next = decoder.next(); next; next = decoder.next())
        lengths.push(next.payload.length);
    }
    expect(lengths).toEqual([8, 0, 611]);
  }
});

test("a length is refused before its bytes are waited for", () => {
  const decoder = new FrameDecoder("control");
  decoder.feed(Buffer.from([0x00, 0x40, 0x00, 0x01, 0x01]));
  expect(() => decoder.next()).toThrow(FrameError);
});

test("only the frames of its own connection are accepted", () => {
  for (const [accepts, frame] of [
    ["control", encodeFrame("output", Buffer.alloc(5))],
    ["output", encodeJson({})],
    ["control", encodeCredit(1, 1)],
    ["control", Buffer.from([0, 0, 0, 0, 9])],
  ] as const) {
    const decoder = new FrameDecoder(accepts);
    decoder.feed(frame);
    expect(() => decoder.next()).toThrow(FrameError);
  }
});

test("a payload shares no memory with anything else", () => {
  const decoder = new FrameDecoder("output");
  decoder.feed(Buffer.concat([encodeFrame("output", Buffer.alloc(10))]));
  expect(decoder.next()?.payload.buffer.byteLength).toBe(10);
});

test("what cannot be a message is refused without being quoted", () => {
  for (const text of ["secret", "null", "7", '"secret"', "{"])
    expect(() => decodeJson(Buffer.from(text))).toThrow(
      "a control frame that holds no message",
    );
  expect(() => decodeJson(Buffer.from([0x22, 0xff, 0x22]))).toThrow(FrameError);
});

test("a frame over the limit is not made", () => {
  expect(() => encodeFrame("output", Buffer.alloc(256 * 1024 + 1))).toThrow(
    FrameError,
  );
});
