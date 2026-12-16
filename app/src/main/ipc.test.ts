import { EventEmitter } from "node:events";
import { METHODS, type Method } from "@goober/protocol";
import type { IpcMain, WebContents } from "electron";
import { beforeEach, expect, test } from "vitest";
import { CHANNEL, type EngineStatus } from "../preload/api.ts";
import type { Link } from "./engine/link.ts";
import type { Outlet } from "./engine/outlet.ts";
import { isJson, MAX_SUBSCRIPTIONS, MAX_TERMINALS, Pages } from "./ipc.ts";

const ORIGIN = "app://goober";

class FakeContents extends EventEmitter {
  readonly sent: unknown[] = [];
  readonly mainFrame = { parent: null, origin: ORIGIN };
  send(channel: string, message: unknown): void {
    this.sent.push([channel, message]);
  }
}

class FakePort extends EventEmitter {
  closed = false;
  readonly posted: unknown[] = [];
  start(): void {}
  postMessage(message: unknown): void {
    this.posted.push(message);
  }
  close(): void {
    this.closed = true;
  }
}

type Handler = (event: object, ...args: unknown[]) => unknown;

let handlers: Map<string, Handler>;
let asked: unknown[][];
let outlets: Outlet[];
let report: (status: EngineStatus) => void;
let page: FakeContents;
let pages: Pages;

beforeEach(() => {
  handlers = new Map();
  asked = [];
  outlets = [];
  const ipc = {
    handle: (name: string, handler: Handler) => handlers.set(name, handler),
    on: (name: string, handler: Handler) => handlers.set(name, handler),
  };
  const link = {
    status: { state: "connecting" },
    invoke: async (...args: unknown[]) => {
      asked.push(args);
      return { result: "done" };
    },
    subscribe: (since: number, outlet: Outlet) => {
      asked.push(["subscribe", since]);
      outlets.push(outlet);
    },
    openTerminal: (id: number, outlet: Outlet) => {
      asked.push(["terminal", id]);
      outlets.push(outlet);
    },
    onStatus: (handler: typeof report) => {
      report = handler;
    },
  };
  pages = new Pages(link as unknown as Link, ipc as unknown as IpcMain);
  page = admit();
});

function admit(): FakeContents {
  const contents = new FakeContents();
  pages.admit(contents as unknown as WebContents);
  return contents;
}

function send(
  channel: string,
  args: unknown[],
  from: object = { sender: page, senderFrame: page.mainFrame },
  ports: FakePort[] = [],
): unknown {
  const handler = handlers.get(channel);
  if (handler === undefined) throw new Error(channel);
  return handler({ ports, ...from }, ...args);
}

const strangers = (): Record<string, object> => {
  const other = new FakeContents();
  const frame = page.mainFrame;
  return {
    "contents that are not a window of ours": {
      sender: other,
      senderFrame: other.mainFrame,
    },
    "a frame inside the page": {
      sender: page,
      senderFrame: { parent: frame, origin: ORIGIN },
    },
    "a document from elsewhere": {
      sender: page,
      senderFrame: { parent: null, origin: "https://example.com" },
    },
    "a document without an origin": {
      sender: page,
      senderFrame: { parent: null, origin: "null" },
    },
    "an origin that only starts like ours": {
      sender: page,
      senderFrame: { parent: null, origin: `${ORIGIN}.example.com` },
    },
    "a frame that is gone": { sender: page, senderFrame: null },
  };
};

test("every channel checks who is asking", async () => {
  for (const [who, from] of Object.entries(strangers())) {
    await expect(
      send(CHANNEL.invoke, ["engine.ping", {}], from),
      who,
    ).rejects.toThrow("refused");
    for (const channel of [CHANNEL.subscribe, CHANNEL.terminal]) {
      const port = new FakePort();
      send(channel, [0], from, [port]);
      expect(port.closed, who).toBe(true);
    }
    send(CHANNEL.watchStatus, [], from);
  }
  report({ state: "reconnecting", cause: "lost" });
  expect(asked).toEqual([]);
  expect(page.sent).toEqual([]);
  // There is no channel that this test does not know of.
  const { status: _outgoing, ...incoming } = CHANNEL;
  expect([...handlers.keys()].sort()).toEqual(Object.values(incoming).sort());
});

test("a method of the engine is passed on", async () => {
  const params = { name: "x", purpose: undefined };
  expect(await send(CHANNEL.invoke, ["channel.create", params])).toEqual({
    result: "done",
  });
  expect(asked).toEqual([["channel.create" satisfies Method, params]]);
});

test("only names from the generated list are methods", async () => {
  expect(METHODS).toContain("events.subscribe");
  for (const method of [
    "engine.stop",
    "events.subscribe",
    "events.unsubscribe",
    "constructor",
    "__proto__",
    "",
    " engine.ping",
    7,
    null,
    undefined,
    ["engine.ping"],
    { toString: () => "engine.ping" },
  ])
    expect(await send(CHANNEL.invoke, [method, {}])).toMatchObject({
      error: { code: "bad_request" },
    });
  expect(asked).toEqual([]);
});

test("parameters have to be an object of plain JSON", async () => {
  const loop: Record<string, unknown> = {};
  loop.a = loop;
  loop.b = loop;
  for (const params of [
    undefined,
    null,
    "x",
    [],
    new Map(),
    new Date(),
    { a: new Uint8Array(3) },
    { a: 1n },
    { a: Number.NaN },
    { a: [undefined] },
    { a: new Array(4_000_000_000) },
    { a: "\ud800" },
    { "\ud800": 1 },
    loop,
  ]) {
    const answer = await send(CHANNEL.invoke, ["engine.ping", params]);
    expect(answer).toMatchObject({ error: { code: "bad_request" } });
  }
  expect(asked).toEqual([]);
});

test("a refusal does not repeat what was sent", async () => {
  for (const args of [
    ["canary", {}],
    ["secrets.set", { key: new Date(), name: "canary" }],
  ])
    expect(JSON.stringify(await send(CHANNEL.invoke, args))).not.toContain(
      "canary",
    );
});

test("JSON may be nested, up to a point", () => {
  const nested = (depth: number): unknown =>
    depth === 0 ? 1 : { a: [nested(depth - 1)] };
  expect(isJson(nested(10))).toBe(true);
  expect(isJson(nested(20))).toBe(false);
  expect(isJson(Array(90_000).fill(0))).toBe(true);
  expect(isJson(Array(200_000).fill(0))).toBe(false);
});

const us = () => ({ sender: page, senderFrame: page.mainFrame });

test("a port is only taken with a place in the log", () => {
  const good = new FakePort();
  send(CHANNEL.subscribe, [4], us(), [good]);
  expect(asked).toEqual([["subscribe", 4]]);
  expect(good.closed).toBe(false);
  for (const since of [-1, 0.5, 2 ** 53, Number.NaN, "4", null, undefined]) {
    const port = new FakePort();
    send(CHANNEL.subscribe, [since], us(), [port]);
    expect(port.closed).toBe(true);
  }
  const two = [new FakePort(), new FakePort()];
  send(CHANNEL.subscribe, [4], us(), two);
  expect(two.every((port) => port.closed)).toBe(true);
  send(CHANNEL.subscribe, [4], us(), []);
  expect(asked).toHaveLength(1);
});

test("a page can only have so many ports, and gets a place back", () => {
  for (const [channel, most] of [
    [CHANNEL.subscribe, MAX_SUBSCRIPTIONS],
    [CHANNEL.terminal, MAX_TERMINALS],
  ] as const) {
    const ports = Array.from({ length: most }, () => new FakePort());
    for (const port of ports) send(channel, [1], us(), [port]);
    expect(ports.some((port) => port.closed)).toBe(false);
    const over = new FakePort();
    send(channel, [1], us(), [over]);
    expect(over.closed).toBe(true);
    ports[0]?.emit("close");
    const next = new FakePort();
    send(channel, [1], us(), [next]);
    expect(next.closed).toBe(false);
  }
});

test("what one page has open ends with it and not with another", () => {
  const other = admit();
  const mine = new FakePort();
  const theirs = new FakePort();
  send(CHANNEL.subscribe, [1], us(), [mine]);
  const them = { sender: other, senderFrame: other.mainFrame };
  send(CHANNEL.subscribe, [1], them, [theirs]);
  page.emit("render-process-gone");
  expect([mine.closed, theirs.closed]).toEqual([true, false]);
  other.emit("destroyed");
  expect(theirs.closed).toBe(true);
  const late = new FakePort();
  send(CHANNEL.subscribe, [1], them, [late]);
  expect(late.closed).toBe(true);
});

test("the status goes to every page that asked, and names no process", () => {
  const other = admit();
  send(CHANNEL.watchStatus, []);
  send(CHANNEL.watchStatus, [], {
    sender: other,
    senderFrame: other.mainFrame,
  });
  report({ state: "reconnecting", cause: "inside_terminal" });
  for (const each of [page, other])
    expect(each.sent).toEqual([
      [CHANNEL.status, { state: "connecting" }],
      [CHANNEL.status, { state: "reconnecting", cause: "inside_terminal" }],
    ]);
});
