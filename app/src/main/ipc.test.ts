import { EventEmitter } from "node:events";
import { METHODS, type Method } from "@goober/protocol";
import type { IpcMain, WebContents } from "electron";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { CHANNEL, type EngineStatus, type LastLook } from "../preload/api.ts";
import type { Link } from "./engine/link.ts";
import type { Outlet } from "./engine/outlet.ts";
import { isJson, MAX_SUBSCRIPTIONS, MAX_TERMINALS, Pages } from "./ipc.ts";

const ORIGIN = "app://goober";
const CANARY_STATE = "canarystatebcdfghjkmpqtvwxz";
const SIGN_IN = `https://auth.openai.com/api/accounts/authorize?state=${CANARY_STATE}&nonce=n`;
const TICKET = "0".repeat(64);
const LOOK: LastLook = {
  settings: { "look.palette": "paper" },
  own: null,
  ground: "#faf9f5",
};

class FakeContents extends EventEmitter {
  readonly sent: [channel: string, message: unknown][] = [];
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
let opened: string[];
let dialogs: {
  contents: unknown;
  answer: PromiseWithResolvers<string | null>;
}[];
let report: (status: EngineStatus) => void;
let kept: unknown[][];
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
      if (args[0] === "chatgpt.sign_in_start")
        return { result: { address: SIGN_IN } };
      return { result: "done" };
    },
    invokeOver: async (outlet: Outlet | undefined, ...args: unknown[]) => {
      asked.push(["over", outlet && outlets.indexOf(outlet), ...args]);
      return { result: "watched" };
    },
    subscribe: (since: number, outlet: Outlet) => {
      asked.push(["subscribe", since]);
      outlets.push(outlet);
    },
    openTerminal: (id: string, credit: number, outlet: Outlet) => {
      asked.push(["terminal", id, credit]);
      outlets.push(outlet);
    },
    onStatus: (handler: typeof report) => {
      report = handler;
    },
  };
  opened = [];
  dialogs = [];
  kept = [];
  pages = new Pages(
    link as unknown as Link,
    ipc as unknown as IpcMain,
    (address) => opened.push(address),
    (contents) => {
      const answer = Promise.withResolvers<string | null>();
      dialogs.push({ contents, answer });
      return answer.promise;
    },
    { last: () => LOOK, keep: (...args) => kept.push(args) },
  );
  page = admit();
});
afterEach(() => {
  vi.useRealTimers();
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

/** The answer is written into the event, so this one takes the event itself. */
const lastLook = (event: object) => handlers.get(CHANNEL.lastLook)?.(event);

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
    send(CHANNEL.watchNotices, [], from);
    click(page);
    send(CHANNEL.openLink, ["https://example.com/"], from);
    await expect(send(CHANNEL.chooseFolder, [], from), who).rejects.toThrow(
      "refused",
    );
    click(page);
    await expect(
      send(CHANNEL.chatgptSignIn, [TICKET], from),
      who,
    ).rejects.toThrow("refused");
    // This one is waited for, so there has to be an answer.
    const asking = { ...from, returnValue: "none" };
    lastLook(asking);
    expect(asking.returnValue, who).toBeNull();
    send(CHANNEL.keepLook, [LOOK], from);
  }
  report({ state: "reconnecting", cause: "lost" });
  pages.notified({ show: "one" });
  expect(kept).toEqual([]);
  expect(opened).toEqual([]);
  expect(dialogs).toEqual([]);
  expect(asked).toEqual([]);
  expect(page.sent).toEqual([]);
  // There is no channel that this test does not know of.
  const {
    status: _,
    menu: __,
    sleep: ___,
    notified: ____,
    ...incoming
  } = CHANNEL;
  expect([...handlers.keys()].sort()).toEqual(Object.values(incoming).sort());
});

test("a page that only just opened hears of the click that opened it, once", () => {
  const heard = () => page.sent.filter(([name]) => name === CHANNEL.notified);
  pages.notified({ show: "one" });
  pages.notified({ show: "two" });
  expect(heard()).toEqual([]);
  send(CHANNEL.watchNotices, []);
  expect(heard()).toEqual([[CHANNEL.notified, { show: "two" }]]);
  send(CHANNEL.watchNotices, []);
  expect(heard()).toHaveLength(1);
  pages.notified({ failed: true });
  expect(heard().at(-1)).toEqual([CHANNEL.notified, { failed: true }]);
});

test("a method of the engine is passed on", async () => {
  const params = { name: "x", purpose: undefined };
  expect(await send(CHANNEL.invoke, ["channel.create", params])).toEqual({
    result: "done",
  });
  expect(asked).toEqual([["channel.create" satisfies Method, params]]);
});

test("what is told to whoever asked goes over the subscription that hears", async () => {
  const other = admit();
  const subscribe = (by: typeof page, hears: boolean) => {
    const port = new FakePort();
    const from = { sender: by, senderFrame: by.mainFrame };
    send(CHANNEL.subscribe, [{ since: 0, hears }], from, [port]);
    return port;
  };
  const watch = () =>
    send(CHANNEL.invoke, ["files.watch", { workspace_id: "w" }]);
  subscribe(other, true);
  // Of the subscriptions of a page, the one that hears isn't always the first.
  subscribe(page, false);
  const heard = subscribe(page, true);
  subscribe(page, false);
  asked = [];
  const params = { workspace_id: "w" };
  for (const method of ["files.watch", "files.unwatch"] satisfies Method[])
    expect(await send(CHANNEL.invoke, [method, params])).toEqual({
      result: "watched",
    });
  // Not over the one of the other page, which came first.
  expect(asked).toEqual([
    ["over", 2, "files.watch", params],
    ["over", 2, "files.unwatch", params],
  ]);
  // Rather over none than over one that nobody listens to.
  heard.emit("close");
  asked = [];
  await watch();
  expect(asked).toEqual([["over", undefined, "files.watch", params]]);
  subscribe(page, true);
  asked = [];
  await watch();
  expect(asked).toEqual([["over", 4, "files.watch", params]]);
});

test("only names from the generated list are methods", async () => {
  expect(METHODS).toContain("events.subscribe");
  for (const method of [
    "engine.stop",
    "events.subscribe",
    "events.unsubscribe",
    // These name a view, or make one that this process knows nothing of.
    "terminal.attach",
    "terminal.bind_stream",
    "terminal.detach",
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
  send(CHANNEL.subscribe, [{ since: 4 }], us(), [good]);
  expect(asked).toEqual([["subscribe", 4]]);
  expect(good.closed).toBe(false);
  for (const since of [-1, 0.5, 2 ** 53, Number.NaN, "4", null, undefined]) {
    const port = new FakePort();
    send(CHANNEL.subscribe, [{ since }], us(), [port]);
    expect(port.closed).toBe(true);
  }
  for (const wish of [4, "4", null, undefined, [4]]) {
    const port = new FakePort();
    send(CHANNEL.subscribe, [wish], us(), [port]);
    expect(port.closed).toBe(true);
  }
  const two = [new FakePort(), new FakePort()];
  send(CHANNEL.subscribe, [{ since: 4 }], us(), two);
  expect(two.every((port) => port.closed)).toBe(true);
  send(CHANNEL.subscribe, [{ since: 4 }], us(), []);
  expect(asked).toHaveLength(1);
});

test("a page can only have so many ports, and gets a place back", () => {
  for (const [channel, most, wish] of [
    [CHANNEL.subscribe, MAX_SUBSCRIPTIONS, { since: 1 }],
    [CHANNEL.terminal, MAX_TERMINALS, { terminal: "t", credit: 1 }],
  ] as const) {
    const ports = Array.from({ length: most }, () => new FakePort());
    for (const port of ports) send(channel, [wish], us(), [port]);
    expect(ports.some((port) => port.closed)).toBe(false);
    const over = new FakePort();
    send(channel, [wish], us(), [over]);
    expect(over.closed).toBe(true);
    if (channel === CHANNEL.terminal)
      expect(over.posted).toMatchObject([
        { ended: "refused", error: { code: "too_many_requests" } },
      ]);
    ports[0]?.emit("close");
    const next = new FakePort();
    send(channel, [wish], us(), [next]);
    expect(next.closed).toBe(false);
  }
});

test("a port for a terminal needs the id of one", () => {
  const good = new FakePort();
  send(CHANNEL.terminal, [{ terminal: "01ABC", credit: 5 }], us(), [good]);
  expect(asked).toEqual([["terminal", "01ABC", 5]]);
  expect(good.closed).toBe(false);
  for (const wish of [
    undefined,
    null,
    "01ABC",
    7,
    [],
    {},
    { terminal: 7, credit: 1 },
    { terminal: "x".repeat(65), credit: 1 },
    { terminal: { toString: () => "01ABC" }, credit: 1 },
  ]) {
    const port = new FakePort();
    send(CHANNEL.terminal, [wish], us(), [port]);
    expect(port.closed).toBe(true);
    expect(port.posted).toMatchObject([
      { ended: "refused", error: { code: "bad_request" } },
    ]);
  }
  expect(asked).toHaveLength(1);
});

test("what one page has open ends with it and not with another", () => {
  const other = admit();
  const mine = new FakePort();
  const theirs = new FakePort();
  send(CHANNEL.subscribe, [{ since: 1 }], us(), [mine]);
  const them = { sender: other, senderFrame: other.mainFrame };
  send(CHANNEL.subscribe, [{ since: 1 }], them, [theirs]);
  // Whoever serves a port has to hear of it, or goes on for nobody.
  const left: number[] = [];
  for (const [i, outlet] of outlets.entries())
    outlet.onClose(() => left.push(i));
  page.emit("render-process-gone");
  expect([mine.closed, theirs.closed]).toEqual([true, false]);
  expect(left).toEqual([0]);
  // The port says so too, a little later.
  mine.emit("close");
  expect(left).toEqual([0]);
  outlets[0]?.post("nobody is there");
  expect(mine.posted).toEqual([]);
  other.emit("destroyed");
  expect(theirs.closed).toBe(true);
  expect(left).toEqual([0, 1]);
  const late = new FakePort();
  send(CHANNEL.subscribe, [{ since: 1 }], them, [late]);
  expect(late.closed).toBe(true);
});

/** What Electron reports when a person clicks. */
const click = (on: FakeContents) => {
  for (const type of ["mouseDown", "mouseUp"])
    on.emit("input-event", {}, { type });
};

test("a link goes to the browser once for each click or key", () => {
  const ask = (address: unknown) => send(CHANNEL.openLink, [address]);
  ask("https://example.com/none");
  expect(opened).toEqual([]);
  click(page);
  ask("https://example.com/1");
  ask("https://example.com/2");
  expect(opened).toEqual(["https://example.com/1"]);
  page.emit("input-event", {}, { type: "rawKeyDown" });
  ask("https://example.com/3");
  expect(opened).toEqual(["https://example.com/1", "https://example.com/3"]);
  // Moving the pointer or scrolling is not doing something.
  for (const type of ["mouseMove", "mouseWheel", "mouseEnter", "char"])
    page.emit("input-event", {}, { type });
  ask("https://example.com/4");
  // And what somebody does in another window counts there.
  click(admit());
  ask("https://example.com/5");
  expect(opened).toHaveLength(2);
});

test("a click does not count for long", () => {
  vi.useFakeTimers({ toFake: ["performance"] });
  const ask = () => send(CHANNEL.openLink, ["https://example.com/"]);
  click(page);
  vi.advanceTimersByTime(5_000);
  ask();
  expect(opened).toEqual([]);
  click(page);
  vi.advanceTimersByTime(4_999);
  ask();
  expect(opened).toHaveLength(1);
});

test("a folder is asked for after a click, and by one dialog at a time", async () => {
  const ask = () => send(CHANNEL.chooseFolder, []);
  expect(await ask()).toBeNull();
  expect(dialogs).toEqual([]);

  click(page);
  const first = ask();
  expect(dialogs.map(({ contents }) => contents)).toEqual([page]);
  click(page);
  expect(await ask()).toBeNull();
  expect(dialogs).toHaveLength(1);
  dialogs[0]?.answer.resolve("/chosen");
  expect(await first).toBe("/chosen");

  // That one is over, also when it ended badly.
  click(page);
  const second = ask();
  dialogs[1]?.answer.reject(new Error("no window"));
  await expect(second).rejects.toThrow("no window");
  click(page);
  const third = ask();
  dialogs[2]?.answer.resolve(null);
  expect(await third).toBeNull();
  // The click went into the dialog and not into a link.
  send(CHANNEL.openLink, ["https://example.com/"]);
  expect(opened).toEqual([]);
});

test("chatgpt_url_main_only: a page cannot start a sign-in itself", async () => {
  expect(
    await send(CHANNEL.invoke, ["chatgpt.sign_in_start", { ticket: TICKET }]),
  ).toMatchObject({ error: { code: "bad_request" } });
  expect(asked).toEqual([]);
});

test("chatgpt_url_main_only: a sign-in opens after a click, and the page gets no address", async () => {
  const ask = () => send(CHANNEL.chatgptSignIn, [TICKET]);
  expect(await ask()).toEqual({ error: "no_click" });
  expect(asked).toEqual([]);
  click(page);
  const answer = await ask();
  expect(answer).toEqual({ state: "waiting" });
  expect(opened).toEqual([SIGN_IN]);
  // Nothing that the page got holds the address or its values.
  expect(JSON.stringify([answer, page.sent])).not.toContain(CANARY_STATE);
  // The click is used up.
  expect(await ask()).toEqual({ error: "no_click" });
  expect(opened).toHaveLength(1);
});

test("GitHub is asked for a project only after a click", async () => {
  const set = (on?: unknown) =>
    send(CHANNEL.invoke, ["project.set_pr_status", { id: "p", on }]);
  const refused = { error: { code: "no_click" } };
  // Whatever is not plainly off could be taken for on.
  for (const on of [true, "true", 1, null, undefined])
    expect(await set(on)).toMatchObject(refused);
  // What somebody does in another window counts there.
  click(admit());
  expect(await set(true)).toMatchObject(refused);
  expect(asked).toEqual([]);

  click(page);
  expect(await set(true)).toEqual({ result: "done" });
  expect(asked).toEqual([["project.set_pr_status", { id: "p", on: true }]]);
  // The click is used up, also for a link.
  expect(await set(true)).toMatchObject(refused);
  send(CHANNEL.openLink, ["https://example.com/"]);
  expect(opened).toEqual([]);
  expect(asked).toHaveLength(1);
});

test("the servers of a repository are asked only after a click", async () => {
  const params = { id: "r", hosts: ["github.com"] };
  const fetch = () => send(CHANNEL.invoke, ["repository.fetch", params]);
  const refused = { error: { code: "no_click" } };
  expect(await fetch()).toMatchObject(refused);
  expect(asked).toEqual([]);
  click(page);
  expect(await fetch()).toEqual({ result: "done" });
  expect(asked).toEqual([["repository.fetch", params]]);
  expect(await fetch()).toMatchObject(refused);
});

test("to stop asking GitHub takes no click, and uses none up", async () => {
  click(page);
  expect(
    await send(CHANNEL.invoke, [
      "project.set_pr_status",
      { id: "p", on: false },
    ]),
  ).toEqual({ result: "done" });
  send(CHANNEL.openLink, ["https://example.com/"]);
  expect(opened).toHaveLength(1);
});

test("a coding tool is started only after a click, and one click starts one", async () => {
  const START = { preview_id: "p", cols: 80, rows: 24 };
  const start = () => send(CHANNEL.invoke, ["handoff.confirm", START]);
  const refused = { error: { code: "no_click" } };
  expect(await start()).toMatchObject(refused);
  // What somebody does in another window counts there.
  click(admit());
  expect(await start()).toMatchObject(refused);
  expect(asked).toEqual([]);

  click(page);
  // Looking at what it would get takes none, and uses none up.
  await send(CHANNEL.invoke, ["handoff.preview", { session_id: "s" }]);
  expect(await start()).toEqual({ result: "done" });
  expect(await start()).toMatchObject(refused);
  expect(asked).toEqual([
    ["handoff.preview", { session_id: "s" }],
    ["handoff.confirm", START],
  ]);
});

test.each([
  ["review.send", { preview_id: "p", cols: 80, rows: 24 }],
  ["review.send_now", { id: "s", reason: null, cols: 80, rows: 24 }],
] as const)(
  "%s takes a click, and one click sends one",
  async (method, params) => {
    const go = () => send(CHANNEL.invoke, [method, params]);
    const refused = { error: { code: "no_click" } };
    expect(await go()).toMatchObject(refused);
    // What somebody does in another window counts there.
    click(admit());
    expect(await go()).toMatchObject(refused);
    expect(asked).toEqual([]);

    click(page);
    // To look at it, and to take it back, takes none and uses none up.
    await send(CHANNEL.invoke, ["review.list", { workspace_id: "w" }]);
    await send(CHANNEL.invoke, ["review.cancel", { id: "s" }]);
    expect(await go()).toEqual({ result: "done" });
    expect(await go()).toMatchObject(refused);
    expect(asked.filter(([it]) => it === method)).toEqual([[method, params]]);
  },
);

test("a brief is written only after a click, and one click pays for one", async () => {
  const DRAFT = { session_id: "s", agent_id: "a", shown_micro_usd: 9 };
  const draft = () => send(CHANNEL.invoke, ["handoff.draft", DRAFT]);
  const refused = { error: { code: "no_click" } };
  expect(await draft()).toMatchObject(refused);
  click(admit());
  expect(await draft()).toMatchObject(refused);
  expect(asked).toEqual([]);

  // Neither what it can cost nor its end takes a click, or uses one up.
  click(page);
  for (const free of [
    ["handoff.draft_price", { session_id: "s" }],
    ["handoff.draft_stop", { draft_id: "d" }],
  ])
    expect(await send(CHANNEL.invoke, free)).toEqual({ result: "done" });
  expect(await draft()).toEqual({ result: "done" });
  expect(await draft()).toMatchObject(refused);
  expect(asked.filter(([method]) => method === "handoff.draft")).toEqual([
    ["handoff.draft", DRAFT],
  ]);
  // Nor does it start anything: that takes a click of its own.
  const START = { preview_id: "p", cols: 80, rows: 24 };
  expect(await send(CHANNEL.invoke, ["handoff.confirm", START])).toMatchObject(
    refused,
  );
});

test("an editor is started only after a click", async () => {
  const OPEN = { editor: "zed", workspace_id: "w" };
  const open = () => send(CHANNEL.invoke, ["editors.open", OPEN]);
  expect(await open()).toMatchObject({ error: { code: "no_click" } });
  click(page);
  expect(await open()).toEqual({ result: "done" });
  expect(await open()).toMatchObject({ error: { code: "no_click" } });
  expect(asked).toEqual([["editors.open", OPEN]]);
});

test("only an address that is for the browser gets there", () => {
  for (const address of [
    "http://example.com/",
    "file:///etc/hosts",
    "javascript:alert(1)",
    "https://name@example.com/",
    "",
    7,
    null,
    undefined,
    new URL("https://example.com/"),
  ]) {
    click(page);
    send(CHANNEL.openLink, [address]);
  }
  expect(opened).toEqual([]);
});

test("something on this Mac opens only for a page that shows a terminal and says so", () => {
  const address = "http://localhost:3000/";
  const ask = (address: unknown, from?: unknown) => {
    click(page);
    send(CHANNEL.openLink, [address, from]);
  };
  ask(address, "terminal");
  expect(opened).toEqual([]);
  const port = new FakePort();
  send(CHANNEL.terminal, [{ terminal: "t", credit: 5 }], us(), [port]);
  for (const from of [undefined, "chat", "Terminal", ["terminal"], true])
    ask(address, from);
  // Saying so helps no other address.
  for (const other of [
    "http://localhost.evil.example/",
    "http://localhost@evil.example/",
    "http://example.com/",
    "file:///etc/hosts",
  ])
    ask(other, "terminal");
  expect(opened).toEqual([]);
  ask(address, "terminal");
  // One click is one link here too.
  send(CHANNEL.openLink, [address, "terminal"]);
  expect(opened).toEqual([address]);
  port.emit("close");
  ask(address, "terminal");
  expect(opened).toHaveLength(1);
});

test("a page hears how the last one looked, and says how it looks", () => {
  const asking = { ...us(), returnValue: undefined };
  lastLook(asking);
  expect(asking.returnValue).toEqual(LOOK);
  send(CHANNEL.keepLook, [{ anything: 1 }]);
  expect(kept).toEqual([[page, { anything: 1 }]]);
});

test("every page hears what the user chose in the menu", () => {
  const other = admit();
  const gone = admit();
  gone.emit("destroyed");
  pages.menu("standard_look");
  for (const each of [page, other])
    expect(each.sent).toEqual([[CHANNEL.menu, "standard_look"]]);
  expect(gone.sent).toEqual([]);
});

test("every page hears that the Mac goes to sleep, and that it woke up", () => {
  const other = admit();
  pages.sleep(true);
  pages.sleep(false);
  for (const each of [page, other])
    expect(each.sent).toEqual([
      [CHANNEL.sleep, true],
      [CHANNEL.sleep, false],
    ]);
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
