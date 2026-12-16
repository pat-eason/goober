import { rm } from "node:fs/promises";
import type { Method, Request } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MAX_CREDIT, type TerminalMessage } from "../../preload/api.ts";
import { Link } from "./link.ts";
import { FakeOutlet } from "./testing/fake-outlet.ts";
import {
  attached,
  type Behaviour,
  type Client,
  StubEngine,
  tempDir,
} from "./testing/stub-engine.ts";
import { MAX_OVERDRAFT } from "./views.ts";

// Only ends a test that has failed. Nothing here depends on speed.
vi.setConfig({ testTimeout: 60_000, hookTimeout: 60_000 });

let dir: string;
let link: Link;
let engines: StubEngine[];

beforeEach(async () => {
  dir = await tempDir();
  engines = [];
  link = new Link({
    dataDir: dir,
    startEngine: async () => ({ outcome: "running" }),
    diagnose: async () => "closed",
    log: () => {},
    timing: { firstPause: 5, longestPause: 20 },
  });
});
afterEach(async () => {
  await link.close();
  await Promise.all(engines.map((engine) => engine.stop()));
  await rm(dir, { recursive: true, force: true });
});

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 50_000, interval: 5 });
const connected = () =>
  until(() => expect(link.status.state).toBe("connected"));

/** A connected engine. Without a `request` it attaches to anything. */
async function start(
  request: Behaviour["request"] = (client, { id }) =>
    client.answer(id, attached()),
) {
  const stub = await StubEngine.start(dir, { request });
  engines.push(stub);
  link.open();
  await connected();
  const [control] = stub.on("control");
  const [stream] = stub.on("stream");
  if (!control || !stream) throw new Error("not connected");
  return { stub, control, stream };
}

type Port = FakeOutlet<TerminalMessage>;

function look(terminal = "t", credit = 1_000): Port {
  const port: Port = new FakeOutlet();
  link.openTerminal(terminal, credit, port);
  return port;
}

const numberOf = ({ params }: Request) => (params as { view: number }).view;
const asked = (client: Client, method: string) =>
  client.requests.filter((request) => request.method === method);
/** What a port got, with bytes as text. */
const seen = (port: Port) =>
  port.posted.map((message) =>
    message instanceof Uint8Array ? Buffer.from(message).toString() : message,
  );
const ping = () => link.invoke("engine.ping" as Method, {});
const refused = (code: string) => ({
  ended: "refused",
  error: expect.objectContaining({ code }),
});

test("a view starts with its size, then the screen, output and the end", async () => {
  const { control, stream } = await start((client, { id }) =>
    client.answer(id, attached(6)),
  );
  const port = look("01ABC", 500);
  await until(() => expect(port.posted).toHaveLength(1));
  const [attach] = asked(control, "terminal.attach") as [Request];
  const view = numberOf(attach);
  expect(attach.params).toEqual({ id: "01ABC", view, credit: 500 });
  stream.output(view, Buffer.from("screen"));
  stream.output(view, Buffer.from("output"));
  stream.output(view, Buffer.alloc(0));
  stream.output(view, Buffer.from("nothing follows the end"));
  await until(() => expect(port.closed).toBe(true));
  await ping();
  expect(seen(port)).toEqual([
    { attached: attached(6) },
    "screen",
    "output",
    { ended: "finished" },
  ]);
  // The engine has ended it, so there is nothing to let go of.
  expect(asked(control, "terminal.detach")).toEqual([]);
});

test("output that overtakes the answer waits for it", async () => {
  let answer: () => void = () => {};
  const { control, stream } = await start((client, { id, method }) => {
    if (method === "terminal.attach")
      answer = () => client.answer(id, attached(3));
    else client.answer(id, {});
  });
  const port = look();
  await until(() => expect(asked(control, "terminal.attach")).toHaveLength(1));
  const view = numberOf(asked(control, "terminal.attach")[0] as Request);
  for (const part of ["abc", "d", ""]) stream.output(view, Buffer.from(part));
  for (let i = 0; i < 20; i++) await ping();
  expect(port.posted).toEqual([]);
  answer();
  await until(() => expect(port.closed).toBe(true));
  expect(seen(port)).toEqual([
    { attached: attached(3) },
    "abc",
    "d",
    { ended: "finished" },
  ]);
});

test("credit goes to the view of its port, and not before there is one", async () => {
  const waiting: (() => void)[] = [];
  const { control, stream } = await start((client, { id }) =>
    waiting.push(() => client.answer(id, attached())),
  );
  const one = look("a");
  const two = look("b");
  one.say(5);
  one.say(7);
  await until(() => expect(waiting).toHaveLength(2));
  expect(stream.credits).toEqual([]);
  for (const answer of waiting) answer();
  await until(() => expect(two.posted).toHaveLength(1));
  two.say(9);
  const views = asked(control, "terminal.attach").map(numberOf);
  await until(() =>
    expect(stream.credits).toEqual([
      [views[0], 12],
      [views[1], 9],
    ]),
  );
});

test("every view has a number of its own, and its output goes nowhere else", async () => {
  const { control, stream } = await start();
  // The same terminal twice, as two pages would.
  const ports = [look("a"), look("a"), look("b")];
  await until(() => expect(ports.every((p) => p.posted[0])).toBe(true));
  const views = asked(control, "terminal.attach").map(numberOf);
  expect(views).toEqual([...views].sort((a, b) => a - b));
  expect(new Set(views).size).toBe(3);
  for (const [i, view] of views.entries())
    stream.output(view, Buffer.from(`for ${i}`));
  stream.output(Math.max(...views) + 1, Buffer.from("nobody"));
  await until(() => expect(ports[2]?.posted).toHaveLength(2));
  expect(ports.map((port) => seen(port)[1])).toEqual([
    "for 0",
    "for 1",
    "for 2",
  ]);
});

test("nothing of an old connection reaches a view of the new one", async () => {
  const first = await start();
  const old = look();
  await until(() => expect(old.posted).toHaveLength(1));
  const oldView = numberOf(
    asked(first.control, "terminal.attach")[0] as Request,
  );
  await first.stub.stop();
  await until(() => expect(old.closed).toBe(true));
  expect(seen(old).at(-1)).toEqual({ ended: "lost" });

  const stub = await StubEngine.start(dir, {
    request: (client, { id }) => client.answer(id, attached()),
  });
  engines.push(stub);
  await until(() => expect(stub.on("stream")).toHaveLength(1));
  await connected();
  const port = look();
  await until(() => expect(port.posted).toHaveLength(1));
  const [control] = stub.on("control") as [Client];
  const view = numberOf(asked(control, "terminal.attach")[0] as Request);
  expect(view).toBeGreaterThan(oldView);
  stub.on("stream")[0]?.output(oldView, Buffer.from("old"));
  stub.on("stream")[0]?.output(view, Buffer.from("new"));
  await until(() => expect(port.posted).toHaveLength(2));
  expect(seen(port)[1]).toBe("new");
  expect(old.posted).toHaveLength(2);
  // Credit for the old one is nobody's either.
  old.say(5);
  await ping();
  expect(stub.on("stream")[0]?.credits).toEqual([]);
});

test("without a connection a port says so at once", async () => {
  const port = look();
  expect(port.posted).toEqual([{ ended: "lost" }]);
  expect(port.closed).toBe(true);
});

test.each(["control", "stream"] as const)(
  "without its %s connection every view is lost, also one that is not attached yet",
  async (which) => {
    const connections = await start((client, { id, params }) => {
      if ((params as { id: string }).id === "a") client.answer(id, attached());
    });
    const ready = look("a");
    const waiting = look("b");
    await until(() => expect(ready.posted).toHaveLength(1));
    connections[which].socket.destroy();
    await until(() => expect(waiting.closed).toBe(true));
    // And not that its request was refused, which would sound final.
    expect(waiting.posted).toEqual([{ ended: "lost" }]);
    expect(ready.posted.at(-1)).toEqual({ ended: "lost" });
  },
);

test("what the engine refuses is passed on with its reason", async () => {
  await start((client, { id }) => client.fail(id, "terminal_not_found"));
  const port = look("gone");
  await until(() => expect(port.closed).toBe(true));
  expect(port.posted).toEqual([refused("terminal_not_found")]);
});

test("a page that stops looking lets the engine know", async () => {
  const held: (() => void)[] = [];
  const { control } = await start((client, { id, method, params }) => {
    const answer = () =>
      client.answer(id, method === "terminal.attach" ? attached() : {});
    if ((params as { id?: string }).id === "late") held.push(answer);
    else answer();
  });
  const port = look();
  await until(() => expect(port.posted).toHaveLength(1));
  port.leave();
  const detached = () => asked(control, "terminal.detach").map(numberOf);
  const views = () => asked(control, "terminal.attach").map(numberOf);
  await until(() => expect(detached()).toEqual([views()[0]]));

  // Two requests on their way can be carried out in either order, so this one
  // is let go of when there is something to let go of.
  const late = look("late");
  await until(() => expect(held).toHaveLength(1));
  late.leave();
  for (let i = 0; i < 5; i++) await ping();
  expect(detached()).toHaveLength(1);
  held[0]?.();
  await until(() => expect(detached()).toEqual(views()));
  expect(late.posted).toEqual([]);
});

test("a page cannot grant more than this process would hold", async () => {
  const { control, stream } = await start();
  const port = look("t", 0);
  await until(() => expect(port.posted).toHaveLength(1));
  port.say(MAX_CREDIT);
  expect(port.closed).toBe(false);
  port.say(1);
  expect(port.posted.at(-1)).toEqual(refused("bad_request"));
  expect(port.closed).toBe(true);
  const [view] = asked(control, "terminal.attach").map(numberOf);
  await until(() => expect(stream.credits).toEqual([[view, MAX_CREDIT]]));
  // The engine is not left with a view that nobody has.
  await until(() =>
    expect(asked(control, "terminal.detach").map(numberOf)).toEqual([view]),
  );
  for (const nonsense of [0, -1, 0.5, "1", null, Number.NaN, {}]) {
    const other = look();
    other.say(nonsense);
    expect(other.posted).toEqual([refused("bad_request")]);
  }
  for (const nonsense of [-1, 0.5, "1", null, Number.NaN, MAX_CREDIT + 1])
    expect(look("t", nonsense as number).posted).toEqual([
      refused("bad_request"),
    ]);
});

test("output that was used up can be granted again, and the snapshot is free", async () => {
  const size = 3 * 1024 * 1024;
  const { control, stream } = await start((client, { id }) =>
    client.answer(id, attached(size)),
  );
  const port = look("t", MAX_CREDIT);
  await until(() => expect(port.posted).toHaveLength(1));
  const [view = 0] = asked(control, "terminal.attach").map(numberOf);
  const part = Buffer.alloc(128 * 1024);
  for (let sent = 0; sent < size; sent += part.length)
    stream.output(view, part);
  stream.output(view, Buffer.from("12345"));
  await until(() => expect(port.posted).toHaveLength(2 + size / part.length));
  // Five bytes of credit are gone, and nothing for the snapshot.
  port.say(5);
  expect(port.closed).toBe(false);
  port.say(1);
  expect(port.posted.at(-1)).toEqual(refused("bad_request"));
});

test("an engine that sends without credit is not read until there is some", async () => {
  const { control, stream } = await start();
  const port = look("t", 0);
  await until(() => expect(port.posted).toHaveLength(1));
  const [view = 0] = asked(control, "terminal.attach").map(numberOf);
  const chunk = Buffer.alloc(128 * 1024);
  const total = 64 * 1024 * 1024;
  let sent = 0;
  const more = () => {
    while (sent < total) {
      sent += chunk.length;
      if (!stream.output(view, chunk)) {
        stream.socket.once("drain", more);
        return;
      }
    }
  };
  more();
  const received = () =>
    port.posted
      .slice(1)
      .reduce((sum, message) => sum + (message as Uint8Array).length, 0);
  await until(() => expect(received()).toBeGreaterThan(MAX_OVERDRAFT));
  let before = -1;
  for (let quiet = 0; quiet < 20; quiet = sent === before ? quiet + 1 : 0) {
    before = sent;
    await ping();
  }
  expect(received()).toBeLessThanOrEqual(MAX_OVERDRAFT + chunk.length);
  expect(sent).toBeLessThan(total / 4);
  // Credit lets it go on, and so does closing the port.
  const stopped = received();
  port.say(chunk.length * 4);
  await until(() => expect(received()).toBeGreaterThan(stopped));
  port.leave();
  await until(() => expect(sent).toBe(total));
});

test("a large snapshot that overtakes its answer does not stop everything", async () => {
  const size = 2 * MAX_OVERDRAFT;
  let answer: (() => void) | undefined;
  const { control, stream } = await start((client, { id, method }) => {
    if (method === "terminal.attach")
      answer = () => client.answer(id, attached(size));
    else client.answer(id, {});
  });
  const port = look("t", 0);
  await until(() => expect(answer).toBeDefined());
  const [view = 0] = asked(control, "terminal.attach").map(numberOf);
  const part = Buffer.alloc(128 * 1024);
  for (let sent = 0; sent < size; sent += part.length)
    stream.output(view, part);
  stream.output(view, Buffer.alloc(0));
  // It is not read to the end, because nobody knows yet that it costs nothing.
  for (let i = 0; i < 20; i++) await ping();
  expect(port.posted).toEqual([]);
  answer?.();
  await until(() => expect(port.posted.at(-1)).toEqual({ ended: "finished" }));
  expect(port.posted).toHaveLength(2 + size / part.length);
});
