import { expect, test, vi } from "vitest";
import type { TerminalMessage } from "../../../preload/api.ts";
import { CREDIT, CREDIT_STEP, Feed, type FeedEvents } from "./feed.ts";

/** A feed whose emulator finishes with a write only when it is told to. */
function setUp() {
  const granted: number[] = [];
  const port = {
    onmessage: undefined as
      | ((event: { data: TerminalMessage }) => void)
      | undefined,
    postMessage: (credit: number) => granted.push(credit),
    close: vi.fn(),
  };
  const writes: { text: string; parsed: () => void }[] = [];
  const emulator = {
    resize: vi.fn(),
    write: (bytes: Uint8Array, parsed: () => void) => {
      writes.push({ text: Buffer.from(bytes).toString("latin1"), parsed });
    },
  };
  const events = {
    restored: vi.fn(),
    moved: vi.fn(),
    ended: vi.fn(),
  } satisfies FeedEvents;
  const feed = new Feed(port as unknown as MessagePort, emulator, events);
  return {
    feed,
    port,
    granted,
    writes,
    emulator,
    events,
    send: (data: TerminalMessage) => port.onmessage?.({ data }),
    attach: (snapshot_bytes = 0) =>
      port.onmessage?.({
        data: { attached: { cols: 80, rows: 24, snapshot_bytes } },
      }),
    /** Finish with the oldest write. */
    parse: () => writes.shift()?.parsed(),
  };
}

const bytes = (size: number) => new Uint8Array(size).fill(0x61);

test("an engine that keeps to the credit can never fill the memory", () => {
  const { feed, attach, send, granted, writes, parse } = setUp();
  attach();
  // A program without end, and an emulator that is now and then done with some.
  let credit = CREDIT;
  let sent = 0;
  const sendAll = () => {
    for (const more of granted.splice(0)) credit += more;
    while (credit > 0) {
      const size = Math.min(credit, 10_000);
      credit -= size;
      sent += size;
      send(bytes(size));
    }
  };
  for (let round = 0; round < 2_000; round++) {
    sendAll();
    parse();
    if (round % 3 === 0) parse();
  }
  expect(sent).toBeGreaterThan(10 * CREDIT);
  expect(feed.mostWaiting).toBe(CREDIT);
  // And nobody who waits is forgotten: it goes on until all has been granted.
  while (writes.length > 0) parse();
  sendAll();
  expect(credit).toBe(0);
  expect(feed.received - feed.parsed).toBeGreaterThan(CREDIT - CREDIT_STEP);
});

test("credit is for what is done with, and not for what has come", () => {
  const { attach, send, granted, parse } = setUp();
  attach();
  send(bytes(CREDIT_STEP));
  send(bytes(CREDIT_STEP));
  expect(granted).toEqual([]);
  parse();
  expect(granted).toEqual([CREDIT_STEP]);
  parse();
  expect(granted).toEqual([CREDIT_STEP, CREDIT_STEP]);
});

test("the snapshot is free, also when a frame is half snapshot", () => {
  const { feed, attach, send, granted, parse, writes, emulator, events } =
    setUp();
  attach(CREDIT_STEP);
  expect(emulator.resize).toHaveBeenCalledWith(80, 24);
  send(bytes(CREDIT_STEP - 10));
  send(bytes(30));
  expect(writes.map(({ text }) => text.length)).toEqual([
    CREDIT_STEP - 10,
    10,
    20,
  ]);
  parse();
  expect(events.restored).not.toHaveBeenCalled();
  parse();
  expect(events.restored).toHaveBeenCalledOnce();
  parse();
  expect(feed.parsed).toBe(20);
  expect(granted).toEqual([]);
});

test("a terminal that has printed nothing is there at once", () => {
  const { attach, events } = setUp();
  attach(0);
  expect(events.restored).toHaveBeenCalledOnce();
});

test("the end comes after everything before it was dealt with", () => {
  const { attach, send, parse, events, port } = setUp();
  attach();
  send(bytes(10));
  send(bytes(10));
  send({ ended: "finished" });
  parse();
  expect(events.ended).not.toHaveBeenCalled();
  parse();
  expect(events.ended).toHaveBeenCalledExactlyOnceWith({ ended: "finished" });
  expect(port.close).toHaveBeenCalledOnce();
});

test("a feed that was closed says nothing more", () => {
  const { feed, attach, send, parse, events, granted } = setUp();
  attach();
  send(bytes(2 * CREDIT_STEP));
  feed.close();
  parse();
  send(bytes(10));
  send({ ended: "lost" });
  expect(granted).toEqual([]);
  expect(events.ended).not.toHaveBeenCalled();
});
