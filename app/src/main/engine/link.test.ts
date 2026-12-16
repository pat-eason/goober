import { rename, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { join } from "node:path";
import type { Method, Outcome } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  Delivery,
  EngineStatus,
  TerminalMessage,
} from "../../preload/api.ts";
import { MAX_WAITING_BYTES, MAX_WAITING_MESSAGES } from "./follower.ts";
import { Link, type LinkOptions, MAX_OPEN_REQUESTS } from "./link.ts";
import { MAX_CREDIT, MAX_OVERDRAFT } from "./terminals.ts";
import { FakeOutlet } from "./testing/fake-outlet.ts";
import {
  type Behaviour,
  event,
  StubEngine,
  tempDir,
} from "./testing/stub-engine.ts";

// Only ends a test that has failed. Nothing here depends on speed.
vi.setConfig({ testTimeout: 60_000, hookTimeout: 60_000 });

const PING = "engine.ping" as Method;

let dir: string;
let link: Link;
let statuses: EngineStatus[];
let engines: StubEngine[];

beforeEach(async () => {
  dir = await tempDir();
  statuses = [];
  engines = [];
});
afterEach(async () => {
  await link.close();
  await Promise.all(engines.map((engine) => engine.stop()));
  await rm(dir, { recursive: true, force: true });
});

const until = (check: () => void | Promise<void>) =>
  vi.waitFor(check, { timeout: 50_000, interval: 5 });

async function engine(behaviour?: Behaviour): Promise<StubEngine> {
  const started = await StubEngine.start(dir, behaviour);
  engines.push(started);
  return started;
}

function open(options: Partial<LinkOptions> = {}): Link {
  link = new Link({
    dataDir: dir,
    startEngine: async () => ({ outcome: "running" }),
    diagnose: async () => "closed",
    log: () => {},
    timing: { firstPause: 5, longestPause: 20 },
    ...options,
  });
  link.onStatus((status) => statuses.push(status));
  link.open();
  return link;
}

const connected = () =>
  until(() => expect(link.status.state).toBe("connected"));
const causes = () =>
  statuses.flatMap((status) => ("cause" in status ? [status.cause] : []));

function follow(since = 0): FakeOutlet<Delivery> {
  const outlet = new FakeOutlet<Delivery>();
  outlet.prompt = true;
  link.subscribe(since, outlet);
  return outlet;
}

const sequence = (outlet: FakeOutlet<Delivery>) =>
  outlet.posted.flatMap((message) =>
    message.push === "event" ? [message.seq] : [],
  );
const range = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => from + i);

test("answers go to the request they belong to", async () => {
  const stub = await engine();
  open();
  await connected();
  const first = link.invoke(PING, { a: 1 });
  const second = link.invoke(PING, {});
  const [control] = stub.on("control");
  await until(() => expect(control?.requests).toHaveLength(2));
  const [one, two] = control?.requests ?? [];
  expect(one).toEqual({ id: one?.id, method: PING, params: { a: 1 } });
  control?.fail(two?.id as number, "bad_params");
  control?.answer(one?.id as number, "one");
  expect(await first).toEqual({ result: "one" });
  expect(await second).toMatchObject({ error: { code: "bad_params" } });
});

test("a request is refused while there is no connection", async () => {
  open();
  expect(await link.invoke(PING, {})).toMatchObject({
    error: { code: "not_connected" },
  });
});

test("a request that was open when the connection went is not sent again", async () => {
  const old = await engine();
  open();
  await connected();
  const lost = link.invoke(PING, {});
  const [before] = old.on("control");
  await until(() => expect(before?.requests).toHaveLength(1));
  const oldId = before?.requests[0]?.id as number;
  await old.stop();
  expect(await lost).toMatchObject({ error: { code: "connection_lost" } });

  const next = await engine();
  await until(() => expect(next.on("control")).toHaveLength(1));
  await connected();
  const [after] = next.on("control");
  const fresh = link.invoke(PING, {});
  await until(() => expect(after?.requests).toHaveLength(1));
  const newId = after?.requests[0]?.id as number;
  expect(newId).not.toBe(oldId);
  // The answer that nobody waits for any more must not go to somebody else.
  after?.answer(oldId, "late");
  after?.answer(newId, "fresh");
  expect(await fresh).toEqual({ result: "fresh" });
});

test("only so many requests can be open", async () => {
  await engine();
  open();
  await connected();
  const all = Array.from({ length: MAX_OPEN_REQUESTS }, () =>
    link.invoke(PING, {}),
  );
  const over = await link.invoke(PING, {});
  expect(over).toMatchObject({ error: { code: "too_many_requests" } });
  await link.close();
  const ended = (await Promise.all(all)) as Outcome[];
  expect(ended.every((outcome) => "error" in outcome)).toBe(true);
});

test("a request that does not fit in a frame is refused and nothing breaks", async () => {
  await engine({ request: (client, { id }) => client.answer(id, "ok") });
  open();
  await connected();
  const huge = { text: "x".repeat(4 * 1024 * 1024) };
  expect(await link.invoke(PING, huge)).toMatchObject({
    error: { code: "bad_request" },
  });
  expect(await link.invoke(PING, {})).toEqual({ result: "ok" });
});

test("a subscription goes on where it was after a reconnect", async () => {
  // Like the engine: everything after the number that was asked for.
  let newest = 5;
  const log: Behaviour = {
    request(client, { id, method, params }) {
      if (method !== "events.subscribe") return;
      client.answer(id, { seq: newest });
      const { since_seq } = params as { since_seq: number };
      for (const seq of range(since_seq + 1, newest)) client.push(event(seq));
    },
  };
  const old = await engine(log);
  open();
  const outlet = follow();
  await until(() => expect(sequence(outlet)).toEqual(range(1, 5)));
  old.followers()[0]?.push(event(6));
  await until(() => expect(sequence(outlet)).toEqual(range(1, 6)));
  await old.stop();
  newest = 9;
  const next = await engine(log);
  await until(() => expect(sequence(outlet)).toEqual(range(1, 9)));
  expect(next.followers()[0]?.requests[0]?.params).toEqual({ since_seq: 6 });
  // Once for each time, which is how a page knows that it was away.
  const taken = outlet.posted.filter(({ push }) => push === "subscribed");
  expect(taken).toEqual([
    { push: "subscribed", seq: 5 },
    { push: "subscribed", seq: 9 },
  ]);
});

test("a subscription whose own connection breaks goes on, and the rest is not touched", async () => {
  const stub = await engine({
    request: (client, { id }) => client.answer(id, { seq: 0 }),
  });
  open();
  const outlet = follow();
  await until(() => expect(stub.followers()).toHaveLength(1));
  stub.followers()[0]?.push(event(1));
  await until(() => expect(sequence(outlet)).toEqual([1]));
  stub.followers()[0]?.socket.destroy();
  await until(() => expect(stub.followers()).toHaveLength(2));
  expect(stub.followers()[1]?.requests[0]?.params).toEqual({ since_seq: 1 });
  expect(causes()).toEqual([]);
});

test("resync_required is passed on and ends the subscription", async () => {
  const stub = await engine({
    request: (client, { id }) => client.answer(id, { seq: 0 }),
  });
  open();
  const outlet = follow();
  await until(() => expect(stub.followers()).toHaveLength(1));
  const [follower] = stub.followers();
  follower?.push(event(1));
  follower?.push({ push: "resync_required" });
  follower?.push(event(2));
  await until(() => expect(outlet.closed).toBe(true));
  expect(outlet.posted.at(-1)).toEqual({ push: "resync_required" });
  expect(sequence(outlet)).toEqual([1]);
  await until(() => expect(follower?.socket.destroyed).toBe(true));
});

test("a page that knows more than the engine has to fetch the state again", async () => {
  await engine({
    request: (client, { id }) => client.fail(id, "since_seq_ahead"),
  });
  open();
  const outlet = follow(900);
  await until(() => expect(outlet.closed).toBe(true));
  expect(outlet.posted).toEqual([{ push: "resync_required" }]);
});

test("two pages each get the log from their own place", async () => {
  const stub = await engine({
    request(client, { id, params }) {
      client.answer(id, { seq: 4 });
      const { since_seq } = params as { since_seq: number };
      for (const seq of range(since_seq + 1, 4)) client.push(event(seq));
    },
  });
  open();
  const one = follow(0);
  const two = follow(3);
  await until(() => expect(sequence(one)).toEqual([1, 2, 3, 4]));
  await until(() => expect(sequence(two)).toEqual([4]));
  one.leave();
  await until(() =>
    expect(stub.followers().filter((f) => !f.socket.destroyed)).toHaveLength(1),
  );
  for (const follower of stub.followers()) follower.push(event(5));
  await until(() => expect(sequence(two)).toEqual([4, 5]));
  expect(sequence(one)).toEqual([1, 2, 3, 4]);
});

test("a slow page stops the reading of its own connection and of no other", async () => {
  const total = 20_000;
  const text = "x".repeat(1_000);
  let sent = 0;
  const stub = await engine({
    request(client, { id, method }) {
      client.answer(id, { seq: total });
      if (method !== "events.subscribe") return;
      // Like the engine, which writes more only when the socket took the last.
      const more = () => {
        while (sent < total)
          if (!client.push(event(++sent, { text }))) {
            client.socket.once("drain", more);
            return;
          }
      };
      more();
    },
  });
  open();
  const outlet = new FakeOutlet<Delivery>();
  link.subscribe(0, outlet);
  await until(() => expect(outlet.posted).toHaveLength(MAX_WAITING_MESSAGES));

  // The answers on the other connection prove that time passes in which more
  // could have arrived.
  let before = -1;
  for (let quiet = 0; quiet < 20; quiet = sent === before ? quiet + 1 : 0) {
    before = sent;
    expect(await link.invoke(PING, {})).toHaveProperty("result");
  }
  expect(outlet.posted).toHaveLength(MAX_WAITING_MESSAGES);
  // What is on its way is in the socket and not in this process. Without back
  // pressure it would be all of it.
  expect(sent).toBeLessThan(total / 4);
  expect(stub.followers()).toHaveLength(1);

  // As the page goes on, so does everything behind it.
  outlet.prompt = true;
  outlet.say(MAX_WAITING_MESSAGES);
  await until(() => expect(sequence(outlet)).toHaveLength(total));
  expect(sequence(outlet)).toEqual(range(1, total));
});

test("a few large messages fill a page's share as well as many small ones", async () => {
  const text = "x".repeat(300 * 1024);
  await engine({
    request(client, { id, method }) {
      client.answer(id, { seq: 0 });
      if (method !== "events.subscribe") return;
      for (const seq of range(1, 40)) client.push(event(seq, { text }));
    },
  });
  open();
  const outlet = new FakeOutlet<Delivery>();
  link.subscribe(0, outlet);
  const enough = Math.ceil(MAX_WAITING_BYTES / text.length);
  await until(() => expect(sequence(outlet)).toHaveLength(enough));
  for (let i = 0; i < 20; i++) await link.invoke(PING, {});
  expect(sequence(outlet)).toHaveLength(enough);
});

test("a stuck page gets nothing more however often the engine restarts", async () => {
  const flood: Behaviour = {
    request(client, { id, method, params }) {
      client.answer(id, { seq: 0 });
      if (method !== "events.subscribe") return;
      const { since_seq } = params as { since_seq: number };
      for (const seq of range(since_seq + 1, since_seq + 1_000))
        client.push(event(seq));
    },
  };
  await engine(flood);
  open();
  const outlet = new FakeOutlet<Delivery>();
  link.subscribe(0, outlet);
  await until(() => expect(outlet.posted).toHaveLength(MAX_WAITING_MESSAGES));
  for (let restart = 0; restart < 3; restart++) {
    await engines.at(-1)?.stop();
    await until(() => expect(link.status.state).not.toBe("connected"));
    await engine(flood);
    await connected();
  }
  for (let i = 0; i < 20; i++) await link.invoke(PING, {});
  expect(outlet.posted).toHaveLength(MAX_WAITING_MESSAGES);
});

test("a page that miscounts loses its subscription", async () => {
  const stub = await engine({
    request: (client, { id }) => client.answer(id, { seq: 0 }),
  });
  open();
  for (const nonsense of [0, -1, 1.5, 2, Number.NaN, "1", null, {}]) {
    const outlet = new FakeOutlet<Delivery>();
    link.subscribe(0, outlet);
    await until(() => expect(outlet.posted).toHaveLength(1));
    outlet.say(nonsense);
    expect(outlet.closed).toBe(true);
  }
  await until(() =>
    expect(stub.followers().every((f) => f.socket.destroyed)).toBe(true),
  );
});

test("a token that changed between reading and using it is read again", async () => {
  let refused = 0;
  const stub: StubEngine = await engine({
    greet(hello) {
      if (hello.token === stub.token) return "welcome";
      refused++;
      void stub.writeToken();
      return { code: "unauthorized" };
    },
  });
  await stub.writeToken("0".repeat(64));
  open();
  await connected();
  expect(refused).toBeGreaterThan(0);
});

test("a token that stays wrong is not tried forever at once", async () => {
  let asked = 0;
  await engine({
    greet: () => {
      asked++;
      return { code: "unauthorized" };
    },
  });
  open({ timing: { firstPause: 60_000, longestPause: 60_000 } });
  await until(() => expect(causes()).toEqual(["closed"]));
  expect(asked).toBe(3);
});

test("an engine of another version is named, and waited for", async () => {
  const old = await engine({ greet: () => ({ code: "protocol_mismatch" }) });
  open();
  await until(() => expect(causes()).toContain("other_version"));
  await old.stop();
  await engine();
  await connected();
  expect(causes()[0]).toBe("other_version");
});

test("an engine that does not check the version is checked", async () => {
  await engine({ version: { major: 0, minor: 2 } });
  open();
  await until(() => expect(causes()).toContain("other_version"));
});

test("a socket that nobody listens on leads to a new engine", async () => {
  await (await engine()).stop();
  // Node removes its socket, and a killed engine does not.
  const path = join(dir, "run/engine.sock");
  const server = createServer();
  await new Promise<void>((resolve) => server.listen(`${path}.x`, resolve));
  await rename(`${path}.x`, path);
  await new Promise((resolve) => server.close(resolve));
  let starts = 0;
  open({
    startEngine: async () => {
      starts++;
      await engine();
      return { outcome: "started" };
    },
  });
  await connected();
  expect(starts).toBe(1);
  // The first start is not trouble, so nothing is said about it.
  expect(causes()).toEqual([]);
});

test("one engine is started at a time", async () => {
  let starting = 0;
  let most = 0;
  let starts = 0;
  open({
    startEngine: async () => {
      most = Math.max(most, ++starting);
      starts++;
      await new Promise((resolve) => setTimeout(resolve, 2));
      starting--;
      return { outcome: "running" };
    },
  });
  await until(() => expect(starts).toBeGreaterThan(3));
  expect(most).toBe(1);
  expect(new Set(causes())).toEqual(new Set(["no_engine"]));
});

test("an engine that gives up is told apart from none", async () => {
  const lines: string[] = [];
  open({
    startEngine: async () => ({ outcome: "failed", complaint: "no disk" }),
    log: (line) => lines.push(line),
  });
  await until(() => expect(causes()).toContain("start_failed"));
  expect(lines).toContain("the engine did not start: no disk");
});

test("a connection that ends before any answer is looked into", async () => {
  for (const cause of ["inside_terminal", "closed"] as const) {
    const stub = await engine({ greet: () => "hang_up" });
    const asked: string[] = [];
    open({
      diagnose: async (lock) => {
        asked.push(lock);
        return cause;
      },
    });
    await until(() => expect(causes().at(-1)).toBe(cause));
    expect(asked[0]).toBe(join(dir, "run/lock"));
    await link.close();
    await stub.stop();
  }
});

test("closing lets the engine have what was sent", async () => {
  const stub = await engine();
  open();
  await connected();
  // More than a socket holds, so some of it is still here when it closes.
  const text = "x".repeat(1024 * 1024);
  const answers = [link.invoke(PING, { text }), link.invoke(PING, { text })];
  await link.close();
  for (const answer of await Promise.all(answers))
    expect(answer).toMatchObject({ error: { code: "connection_lost" } });
  await until(() => expect(stub.on("control")[0]?.requests).toHaveLength(2));
  expect(await link.invoke(PING, {})).toHaveProperty("error");
});

test("closing ends every port and starts nothing more", async () => {
  const stub = await engine({
    request: (client, { id }) => client.answer(id, { seq: 0 }),
  });
  let starts = 0;
  open({
    startEngine: async () => {
      starts++;
      return { outcome: "running" };
    },
  });
  const outlet = follow();
  await until(() => expect(outlet.posted).toHaveLength(1));
  const terminal = new FakeOutlet<TerminalMessage>();
  link.openTerminal(1, terminal);
  await link.close();
  expect(outlet.closed).toBe(true);
  expect(terminal.posted).toEqual([{ closed: "lost" }]);
  await until(() =>
    expect(stub.clients.every((client) => client.socket.destroyed)).toBe(true),
  );
  expect(starts).toBe(0);
});

async function terminal(id = 7) {
  const stub = await engine({
    request: (client, { id }) => client.answer(id, {}),
  });
  open();
  await connected();
  const outlet = new FakeOutlet<TerminalMessage>();
  link.openTerminal(id, outlet);
  const stream = stub.on("stream")[0];
  if (stream === undefined) throw new Error("no stream connection");
  return { stub, outlet, stream };
}

test("credit goes to the engine and output comes to the port of its terminal", async () => {
  const { outlet, stream } = await terminal();
  const other = new FakeOutlet<TerminalMessage>();
  link.openTerminal(0xffff_ffff, other);
  outlet.say(1_000);
  other.say(5);
  await until(() =>
    expect(stream.credits).toEqual([
      [7, 1_000],
      [0xffff_ffff, 5],
    ]),
  );
  stream.output(7, Buffer.from("hello"));
  stream.output(8, Buffer.from("nobody"));
  stream.output(0xffff_ffff, Buffer.from("world"));
  await until(() => expect(other.posted).toHaveLength(1));
  const text = (message: unknown) =>
    Buffer.from(message as Uint8Array).toString();
  expect(outlet.posted.map(text)).toEqual(["hello"]);
  expect(other.posted.map(text)).toEqual(["world"]);
});

test("an engine that sends without credit is not read until there is some", async () => {
  const { outlet, stream } = await terminal();
  const chunk = Buffer.alloc(128 * 1024);
  const total = 64 * 1024 * 1024;
  let sent = 0;
  const more = () => {
    while (sent < total) {
      sent += chunk.length;
      if (!stream.output(7, chunk)) {
        stream.socket.once("drain", more);
        return;
      }
    }
  };
  more();
  const received = () =>
    outlet.posted.reduce((sum, m) => sum + (m as Uint8Array).length, 0);
  await until(() => expect(received()).toBeGreaterThan(MAX_OVERDRAFT));
  let before = -1;
  for (let quiet = 0; quiet < 20; quiet = sent === before ? quiet + 1 : 0) {
    before = sent;
    await link.invoke(PING, {});
  }
  expect(received()).toBeLessThanOrEqual(MAX_OVERDRAFT + chunk.length);
  expect(sent).toBeLessThan(total / 4);
  // Credit lets it go on, and so does closing the port.
  const stopped = received();
  outlet.say(chunk.length * 4);
  await until(() => expect(received()).toBeGreaterThan(stopped));
  outlet.leave();
  await until(() => expect(sent).toBe(total));
});

test("a page cannot grant more than this process would hold", async () => {
  const { outlet, stream } = await terminal();
  outlet.say(MAX_CREDIT);
  expect(outlet.closed).toBe(false);
  outlet.say(1);
  expect(outlet.posted).toEqual([{ closed: "refused" }]);
  expect(outlet.closed).toBe(true);
  await until(() => expect(stream.credits).toEqual([[7, MAX_CREDIT]]));
  for (const nonsense of [0, -1, 0.5, "1", null, Number.NaN]) {
    const port = new FakeOutlet<TerminalMessage>();
    link.openTerminal(7, port);
    port.say(nonsense);
    expect(port.posted).toEqual([{ closed: "refused" }]);
  }
});

test("a terminal has one port, and only something with an id is a terminal", async () => {
  await terminal();
  for (const id of [7, -1, 1.5, 2 ** 32, "8", null]) {
    const port = new FakeOutlet<TerminalMessage>();
    link.openTerminal(id as number, port);
    expect(port.posted).toEqual([{ closed: "refused" }]);
  }
});

test("a lost connection ends the ports, and they can be opened again", async () => {
  const { stub, outlet, stream } = await terminal();
  stream.socket.destroy();
  await until(() => expect(outlet.posted).toEqual([{ closed: "lost" }]));
  expect(outlet.closed).toBe(true);
  // One without the other is of no use, so both connections are made again.
  await until(() => expect(stub.on("stream")).toHaveLength(2));
  await connected();
  expect(stub.on("control")).toHaveLength(2);
  const again = new FakeOutlet<TerminalMessage>();
  link.openTerminal(7, again);
  stub.on("stream")[1]?.output(7, Buffer.from("x"));
  await until(() => expect(again.posted).toHaveLength(1));
});
