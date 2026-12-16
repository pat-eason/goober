// Runs the engine with 300 terminals and measures its memory. Start it with
// scripts/smoke-300.sh, which builds the engine first.
//
// The engine is the real program, in a data directory of its own, and this is
// an app as far as it can tell. No API key is asked for or stored. The user
// whose terminals these are has an empty home folder, so nobody's own start-up
// files run.
//
//   --soak          run for hours and judge growth instead of size
//   --minutes N     how long the soak takes (480)
//   --sessions N    terminals (300)
//   --active N      how many of them stream (10)
//   --seconds N     how long they stream without --soak (60)
//   --out FILE      the report (bench/results/smoke-300.json, soak-engine.json)

import { execFileSync, spawn } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { connect, type Socket } from "node:net";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import type {
  Attached,
  Hello,
  Page,
  Reply,
  StreamBinding,
  Terminal,
  Versioned,
} from "../packages/protocol/src/generated/index.js";

const ROOT = resolve(import.meta.dirname, "..");
const ENGINE = join(ROOT, "target/release/goober-engine");
const LOADGEN = join(ROOT, "target/release/loadgen");

/** The type byte of each kind of frame. */
const CONTROL = 1;
const OUTPUT = 2;
const CREDIT = 3;

/** Output that may be on its way to a view. */
const WINDOW = 1024 * 1024;

/** What a process started by the system gets. */
const DESCRIPTORS = 256;

const { values: args } = parseArgs({
  options: {
    soak: { type: "boolean", default: false },
    minutes: { type: "string", default: "480" },
    sessions: { type: "string", default: "300" },
    active: { type: "string", default: "10" },
    seconds: { type: "string", default: "60" },
    out: { type: "string" },
  },
});
const sessions = Number(args.sessions);
const active = Number(args.active);
const minutes = Number(args.minutes);

function frame(type: number, payload: Uint8Array): Buffer {
  const header = Buffer.alloc(5);
  header.writeUInt32BE(payload.length);
  header[4] = type;
  return Buffer.concat([header, payload]);
}

/** One connection, as a stream of frames. */
class Connection {
  readonly #socket: Socket;
  #rest: Buffer = Buffer.alloc(0);
  onFrame: (type: number, payload: Buffer) => void = () => {};
  closed = false;

  constructor(path: string) {
    this.#socket = connect(path);
    this.#socket.on("data", (data) => this.#take(data));
    this.#socket.on("close", () => {
      this.closed = true;
    });
    this.#socket.on("error", () => {});
  }

  #take(data: Buffer): void {
    this.#rest = this.#rest.length ? Buffer.concat([this.#rest, data]) : data;
    while (this.#rest.length >= 5) {
      const end = 5 + this.#rest.readUInt32BE(0);
      if (this.#rest.length < end) break;
      const type = this.#rest[4] as number;
      const payload = this.#rest.subarray(5, end);
      this.#rest = this.#rest.subarray(end);
      this.onFrame(type, payload);
    }
  }

  send(type: number, payload: Uint8Array): void {
    this.#socket.write(frame(type, payload));
  }

  async enter(hello: Hello): Promise<void> {
    const answered = new Promise<Buffer>((resolve) => {
      this.onFrame = (_, payload) => resolve(payload);
    });
    this.send(CONTROL, Buffer.from(JSON.stringify(hello)));
    const reply = JSON.parse((await answered).toString()) as Reply;
    if (!("welcome" in reply)) throw new Error(JSON.stringify(reply));
  }

  end(): void {
    this.#socket.destroy();
  }
}

/** The app's side: two connections, and views that take all they get. */
class App {
  readonly #control: Connection;
  readonly #stream: Connection;
  readonly #waiting = new Map<number, (answer: Answer) => void>();
  #requests = 0;
  #views = 0;
  received = 0;

  private constructor(control: Connection, stream: Connection) {
    this.#control = control;
    this.#stream = stream;
  }

  static async enter(runDir: string): Promise<App> {
    const socket = join(runDir, "engine.sock");
    const token = readFileSync(join(runDir, "token"), "utf8");
    const hello = {
      protocol: { major: 0, minor: 1 },
      client_kind: "app",
      token,
    } as const;
    const control = new Connection(socket);
    await control.enter({ ...hello, channel: "control" });
    const stream = new Connection(socket);
    const app = new App(control, stream);
    control.onFrame = (_, payload) => app.#answer(payload);
    const { binding } = await app.call<StreamBinding>("terminal.bind_stream");
    await stream.enter({ ...hello, channel: "stream", binding });
    stream.onFrame = (type, payload) => app.#output(type, payload);
    return app;
  }

  #answer(payload: Buffer): void {
    const answer = JSON.parse(payload.toString()) as Answer;
    this.#waiting.get(answer.id)?.(answer);
    this.#waiting.delete(answer.id);
  }

  /** Give back the credit that a frame of output used up. */
  #output(type: number, payload: Buffer): void {
    if (type !== OUTPUT) throw new Error(`a frame of type ${type}`);
    const bytes = payload.length - 4;
    this.received += bytes;
    const credit = Buffer.alloc(8);
    payload.copy(credit, 0, 0, 4);
    credit.writeUInt32BE(bytes, 4);
    if (bytes > 0) this.#stream.send(CREDIT, credit);
  }

  async call<T>(method: string, params: object = {}): Promise<T> {
    const id = ++this.#requests;
    const answered = new Promise<Answer>((resolve) => {
      this.#waiting.set(id, resolve);
    });
    const request = JSON.stringify({ id, method, params });
    this.#control.send(CONTROL, Buffer.from(request));
    const answer = await answered;
    if (answer.error) throw new Error(`${method}: ${answer.error.code}`);
    return answer.result as T;
  }

  async spawn(argv: string[]): Promise<string> {
    const params = { argv, cols: 120, rows: 40 };
    const done = await this.call<Versioned<Terminal>>("terminal.spawn", params);
    return done.value.id;
  }

  async attach(id: string): Promise<number> {
    const view = ++this.#views;
    await this.call<Attached>("terminal.attach", { id, view, credit: WINDOW });
    return view;
  }

  leave(): void {
    this.#control.end();
    this.#stream.end();
  }
}

interface Answer {
  id: number;
  result?: unknown;
  error?: { code: string };
}

/** What Activity Monitor shows for the engine, in bytes. */
function footprint(pid: number, dir: string): number {
  const file = join(dir, "footprint.json");
  execFileSync("/usr/bin/footprint", ["-p", String(pid), "-j", file], {
    stdio: "ignore",
  });
  const report = JSON.parse(readFileSync(file, "utf8"));
  return report.processes[0].auxiliary.phys_footprint as number;
}

/** Seconds of CPU time the engine has used, without its children. */
function cpuSeconds(pid: number): number {
  const ps = execFileSync("/bin/ps", ["-o", "time=", "-p", String(pid)]);
  const parts = ps.toString().trim().split(":").map(Number);
  return parts.reduce((total, part) => total * 60 + part, 0);
}

/** B1, from the table of the decision gate. */
function memoryLimit(): number {
  const results = readFileSync(join(ROOT, "bench/RESULTS.md"), "utf8");
  const row = results.split("\n").find((line) => line.startsWith("| B1 |"));
  const limit = row?.match(/<= ([\d,]+) MB/)?.[1];
  if (!limit) throw new Error("bench/RESULTS.md has no limit for B1");
  return Number(limit.replaceAll(",", ""));
}

const mb = (bytes: number): number => Math.round(bytes / 1e4) / 100;

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = sorted.length / 2;
  const [low, high] = [Math.ceil(middle) - 1, Math.floor(middle)];
  return ((sorted[low] as number) + (sorted[high] as number)) / 2;
}

/** How fast the samples rise, by least squares, for one unit of `at`. */
function slope(samples: { at: number; value: number }[]): number {
  const mean = (values: number[]) =>
    values.reduce((sum, value) => sum + value, 0) / values.length;
  const at = mean(samples.map((it) => it.at));
  const value = mean(samples.map((it) => it.value));
  const over = samples.map((it) => (it.at - at) * (it.value - value));
  const under = samples.map((it) => (it.at - at) ** 2);
  return mean(over) / mean(under);
}

/** Start the engine, with as few descriptors as the system would give it. */
async function startEngine(dir: string) {
  const home = join(dir, "home");
  mkdirSync(home, { mode: 0o700 });
  // Node raises its own limit and would pass that on.
  const start = `ulimit -Sn ${DESCRIPTORS}; exec "$0"`;
  const engine = spawn("/bin/sh", ["-c", start, ENGINE], {
    env: {
      GOOBER_DATA_DIR: join(dir, "d"),
      HOME: home,
      SHELL: "/bin/zsh",
      PATH: "/usr/bin:/bin",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  engine.stderr.on("data", (data) => {
    log = (log + data).slice(-100_000);
  });
  const ended = new Promise<number | null>((resolve) => {
    engine.on("exit", (code) => resolve(code));
  });
  const lines = createInterface({ input: engine.stdout });
  const ready = new Promise<void>((resolve) => lines.once("line", resolve));
  const code = await Promise.race([ready, ended]);
  if (typeof code === "number") throw new Error(`no engine:\n${log}`);
  return { engine, ended, log: () => log, runDir: join(dir, "d/run") };
}

type Report = Record<string, unknown> & { passes: boolean };

async function measure(dir: string): Promise<Report> {
  const { engine, ended, log, runDir } = await startEngine(dir);
  const pid = engine.pid as number;
  // Ctrl-C, or whoever started this.
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, () => {
      engine.kill("SIGTERM");
      void ended.then(() => {
        rmSync(dir, { recursive: true, force: true });
        process.exit(130);
      });
    });
  }
  try {
    const app = await App.enter(runDir);
    const before = footprint(pid, dir);
    const started = Date.now();
    const ids: string[] = [];
    for (let seed = 0; seed < sessions; seed++) {
      const argv = [LOADGEN, "idle-fill", "--lines=2000", "--cols=120"];
      argv.push(`--seed=${seed}`);
      if (seed < active) argv.push("--then-stream=1000000");
      ids.push(await app.spawn(argv));
    }
    const spawnSeconds = (Date.now() - started) / 1000;
    const streaming = ids.slice(0, active);
    for (const id of streaming) await app.attach(id);
    await sleep(3_000);
    for (const id of streaming) {
      await app.call("terminal.input", { id, data: "\r" });
    }

    const common = {
      sessions,
      active,
      descriptors: DESCRIPTORS,
      before_mb: mb(before),
      spawn_total_s: spawnSeconds,
    };
    const judged = args.soak
      ? await soak(app, pid, dir, ids)
      : await smoke(app, pid, dir);
    const alive = await running(app);
    const lost = ids.filter((id) => !alive.has(id)).length;
    app.leave();
    const limited = log().includes(`before=${DESCRIPTORS} `);
    const passes = judged.passes && lost === 0 && limited;
    return { ...common, ...judged, sessions_lost: lost, limited, passes };
  } finally {
    engine.kill("SIGTERM");
    const code = await ended;
    if (code !== 0) console.error(`the engine ended with ${code}:\n${log()}`);
  }
}

/** The terminals whose programs run. */
async function running(app: App): Promise<Set<string>> {
  const found = new Set<string>();
  let after: number | null = null;
  do {
    const params: object = after === null ? {} : { after };
    const page: Page<Terminal> = await app.call("terminal.list", params);
    for (const it of page.items) if (it.state === "running") found.add(it.id);
    after = page.next;
  } while (after !== null && found.size < sessions);
  return found;
}

async function smoke(app: App, pid: number, dir: string): Promise<Report> {
  const seconds = Number(args.seconds);
  const [before, cpu] = [app.received, cpuSeconds(pid)];
  await sleep(seconds * 1000);
  const size = mb(footprint(pid, dir));
  const limit = memoryLimit();
  return {
    tool: "smoke-300",
    seconds,
    engine_footprint_mb: size,
    limit_mb: limit,
    stream_mb_per_s: mb((app.received - before) / seconds),
    engine_cpu_pct: Math.round(((cpuSeconds(pid) - cpu) / seconds) * 1000) / 10,
    passes: size <= limit,
  };
}

/** One view that comes and goes, and one program that does, every so often. */
async function churn(app: App, ids: string[], round: number): Promise<void> {
  const id = ids[round % ids.length] as string;
  const view = await app.attach(id);
  const rows = round % 2 === 0 ? 40 : 41;
  await app.call("terminal.resize", { id, cols: 120, rows });
  await app.call("terminal.detach", { view });
  const short = await app.spawn(["echo", "hello"]);
  await app.attach(short);
  await app.call("terminal.close", { id: short });
}

/**
 * Growth is judged between the sixteenth of the time that comes after the
 * first, and the last sixteenth: after 30 to 60 minutes of 8 hours, and during
 * the last 30.
 */
async function soak(
  app: App,
  pid: number,
  dir: string,
  ids: string[],
): Promise<Report> {
  const total = minutes * 60_000;
  const every = Math.min(60_000, total / 160);
  const started = Date.now();
  const samples: { at: number; value: number }[] = [];
  let round = 0;
  let next = 0;
  while (Date.now() - started < total) {
    const wait = Math.min(10_000, every);
    await sleep(wait);
    await churn(app, ids, round++);
    const at = Date.now() - started;
    if (at >= next) {
      samples.push({ at: at / 3_600_000, value: mb(footprint(pid, dir)) });
      next = at - (at % every) + every;
    }
  }
  const hours = total / 3_600_000;
  const between = (from: number, to: number) =>
    samples.filter((it) => it.at >= from * hours && it.at <= to * hours);
  const first = between(1 / 16, 2 / 16).map((it) => it.value);
  const last = between(15 / 16, 1).map((it) => it.value);
  const settled = samples.filter((it) => it.at >= hours / 16);
  const [base, end] = [median(first), median(last)];
  const growth = Math.round(((end - base) / base) * 10_000) / 100;
  const perHour = Math.round(slope(settled) * 1000) / 1000;
  return {
    tool: "soak-engine",
    minutes,
    churns: round,
    baseline_mb: base,
    final_mb: end,
    growth_pct: growth,
    growth_mb_per_hour: perHour,
    growth_pct_per_hour: Math.round((perHour / base) * 1e5) / 1e3,
    limit_pct: 5,
    samples_mb: samples.map((it) => [Math.round(it.at * 1e4) / 1e4, it.value]),
    passes: growth <= 5,
  };
}

const name = args.soak ? "soak-engine.json" : "smoke-300.json";
const out = resolve(args.out ?? join(ROOT, "bench/results", name));
// Short, because a socket's path may have 103 bytes.
const dir = mkdtempSync("/tmp/gb-");
let report: Report;
try {
  report = await measure(dir);
} finally {
  rmSync(dir, { recursive: true, force: true });
}
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, `${JSON.stringify(report, null, 2)}\n`);
const { samples_mb: _, ...summary } = report;
console.log(JSON.stringify(summary, null, 2));
process.exitCode = report.passes ? 0 : 1;
