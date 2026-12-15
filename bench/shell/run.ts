// Runs one scenario: starts the engine's stream server, starts the benchmark
// app against it, and writes one JSON report.
//
//   node bench/shell/run.ts <scenario> [--out report.json]

import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";
import { EngineClient } from "../../app/bench/engine-client.ts";
import {
  epoch,
  type Fixture,
  type Perturb,
  percentile,
  type RunPlan,
  round,
  type Scenario,
  sleep,
  type Variant,
} from "../../app/bench/shared.ts";
import { type Program, programs } from "./fixtures.ts";
import { judge, MUST_SURVIVE, table } from "./thresholds.ts";

const ROOT = resolve(import.meta.dirname, "../..");
const ENGINE = join(ROOT, "target/release/engine-bench");
const APP = join(ROOT, "app/dist/bench");
const electron = createRequire(join(ROOT, "app/package.json"))(
  "electron",
) as string;

/** A p95 of fewer samples than this says little. */
const MIN_SAMPLES = 20;

export type Report = Record<string, unknown>;

export interface Options {
  out?: string;
  perturb?: Perturb;
  variant?: Variant | undefined;
  background?: boolean;
  /** Change the scenario, to make a shorter run. */
  change?: (scenario: Scenario) => Scenario;
}

/** Build both sides. Measuring an old build is an easy mistake to make. */
export function build(): void {
  const inherit = { cwd: ROOT, stdio: "inherit" } as const;
  execFileSync(
    "cargo",
    ["build", "--quiet", "--release", "-p", "engine-bench"],
    inherit,
  );
  execFileSync(process.execPath, ["app/bench/build.ts"], inherit);
}

export async function runScenario(
  name: string,
  options: Options = {},
): Promise<Report> {
  const { out, change = (s) => s } = options;
  const file = join(import.meta.dirname, "scenarios", `${name}.json`);
  const scenario = change(JSON.parse(readFileSync(file, "utf8")) as Scenario);
  const run = new Run(scenario, options);
  try {
    const report = await run.measure();
    // No p95 of a load that may stall everything is compared with a limit.
    const judged = scenario.recovery_seconds === undefined;
    const enforce = judged && !options.perturb && !options.change;
    const full = {
      scenario: scenario.name,
      measured_at: new Date().toISOString(),
      colors: "512",
      ...scenario.engine,
      ...report,
      samples: smallestSample(report, enforce),
    };
    if (out) {
      mkdirSync(dirname(out), { recursive: true });
      writeFileSync(out, `${JSON.stringify(full, null, 2)}\n`);
    }
    return full;
  } finally {
    await run.end();
  }
}

/** The smallest count behind any p95 in the report. */
function smallestSample(report: Report, enforce: boolean): number | null {
  const counts = Object.entries(report)
    .filter(([key]) => key.endsWith("_samples") && key !== "memory_samples")
    .map(([, count]) => count as number);
  if (counts.length === 0) return null;
  const samples = Math.min(...counts);
  if (samples < MIN_SAMPLES && enforce)
    throw new Error(`a p95 has only ${samples} samples`);
  return samples;
}

class Run {
  readonly #scenario: Scenario;
  readonly #options: Options;
  /** Short, because it holds a socket. Removed at the end. */
  readonly #dir = mkdtempSync(join(tmpdir(), "gb-"));
  readonly #children = new Set<ChildProcess>();
  #engine: ChildProcess | undefined;
  #socket = "";

  constructor(scenario: Scenario, options: Options) {
    this.#scenario = scenario;
    this.#options = options;
  }

  async measure(): Promise<Report> {
    await this.#startEngine();
    return this.#scenario.cycles > 0 ? this.#restarts() : this.#launch(null);
  }

  /** Start a program of ours. Only these variables are passed on. */
  #spawn(program: string, args: string[]): ChildProcess {
    const env: NodeJS.ProcessEnv = { GOOBER_DATA_DIR: this.#dir };
    for (const name of ["HOME", "PATH", "TMPDIR", "USER", "LANG"])
      if (process.env[name]) env[name] = process.env[name];
    const child = spawn(program, args, {
      cwd: ROOT,
      env,
      stdio: ["pipe", "pipe", "inherit"],
    });
    this.#children.add(child);
    child.once("exit", () => this.#children.delete(child));
    return child;
  }

  async #startEngine(): Promise<void> {
    const {
      sessions,
      active,
      bytes_per_sec,
      colors = "512",
    } = this.#scenario.engine;
    const engine = this.#spawn(ENGINE, [
      "serve",
      `--sessions=${sessions}`,
      `--active=${active}`,
      `--bytes-per-sec=${bytes_per_sec}`,
      `--colors=${colors}`,
    ]);
    this.#engine = engine;
    const lines = createInterface({
      input: engine.stdout as NodeJS.ReadableStream,
    });
    const ready = await Promise.race([
      new Promise<string>((found) => lines.once("line", found)),
      exited(engine).then(() =>
        Promise.reject(new Error("engine ended early")),
      ),
    ]);
    this.#socket = JSON.parse(ready).socket;
  }

  /** One life of the app. In the restart scenario it ends by SIGKILL. */
  async #launch(restart: RunPlan["restart"]): Promise<Report> {
    const planFile = join(this.#dir, "plan.json");
    const out = join(this.#dir, "report.json");
    rmSync(out, { force: true });
    const plan: RunPlan = {
      scenario: this.#scenario,
      socket: this.#socket,
      out,
      perturb: this.#options.perturb ?? null,
      variant: this.#options.variant ?? null,
      background: this.#options.background ?? false,
      restart,
      launched_at: epoch(),
    };
    writeFileSync(planFile, JSON.stringify(plan));
    const app = this.#spawn(electron, [
      APP,
      "--bench",
      planFile,
      // After a kill, macOS would ask whether to reopen the windows.
      "-ApplePersistenceIgnoreState",
      "YES",
    ]);
    app.stdout?.resume();
    const { load_seconds, keystrokes, recovery_seconds = 0 } = this.#scenario;
    const limit = (load_seconds + keystrokes + recovery_seconds + 60) * 1000;
    const timer = setTimeout(() => app.kill("SIGKILL"), limit);
    const ended = exited(app);
    if (restart) {
      while (!existsSync(out) && app.exitCode === null && !app.signalCode)
        await sleep(10);
      app.kill("SIGKILL");
    }
    await ended;
    clearTimeout(timer);
    if (!existsSync(out))
      throw new Error(`the app ended without a report (${app.exitCode})`);
    const { pids, ...report } = JSON.parse(readFileSync(out, "utf8"));
    await allGone(pids);
    return report;
  }

  async #restarts(): Promise<Report> {
    const engine = await EngineClient.connect(this.#socket);
    const { sessions, active } = this.#scenario.engine;
    const fixtures: Fixture[] = [];
    for (const program of programs)
      fixtures.push(await startFixture(engine, program));
    for (let terminal = 0; terminal < active; terminal++)
      await engine.request("input", { terminal, data: "\r" });
    await sleep(2000);
    const before = await engine.request<Stats>("stats");

    const cycles: Cycle[] = [];
    const footprints: number[] = [];
    for (let i = 1; i <= this.#scenario.cycles; i++) {
      const alter_cell = i === this.#scenario.cycles;
      cycles.push((await this.#launch({ fixtures, alter_cell })) as never);
      const { engine_footprint_mb } = await engine.request<Stats>("stats");
      footprints.push(engine_footprint_mb);
    }

    const after = await engine.request<Stats>("stats");
    engine.close();
    const alive = after.terminals
      .filter((t) => !t.ended)
      .map((t) => t.terminal);
    const lost = Array.from({ length: sessions }, (_, i) => i).filter(
      (id) => !alive.includes(id),
    ).length;
    const inputs = (stats: Stats) =>
      stats.terminals.reduce((sum, t) => sum + t.input_bytes, 0);
    if (inputs(after) !== inputs(before))
      throw new Error("restarting the app sent input to a terminal");

    return {
      ...summarize(cycles),
      sessions_lost: lost,
      engine_footprint_before_mb: before.engine_footprint_mb,
      engine_footprint_after_mb: after.engine_footprint_mb,
      engine_footprint_by_cycle_mb: footprints,
      engine_footprint_change_pct: round(
        100 * (after.engine_footprint_mb / before.engine_footprint_mb - 1),
        2,
      ),
      // From after the first attach, which is a one-time step.
      engine_footprint_settled_change_pct: round(
        100 * ((footprints.at(-1) ?? 0) / (footprints[0] ?? 1) - 1),
        2,
      ),
    };
  }

  /** Stop what this run started, by process id, and remove its files. */
  async end(): Promise<void> {
    const engine = this.#engine;
    for (const child of this.#children)
      if (child !== engine) child.kill("SIGKILL");
    if (engine && this.#children.has(engine)) {
      const ended = exited(engine);
      engine.stdin?.end(); // The server stops its terminals and exits.
      const timer = setTimeout(() => engine.kill("SIGKILL"), 15_000);
      await ended;
      clearTimeout(timer);
    }
    rmSync(this.#dir, { recursive: true, force: true, maxRetries: 5 });
  }
}

interface Stats {
  engine_footprint_mb: number;
  terminals: { terminal: number; input_bytes: number; ended: boolean }[];
}

interface WindowReport {
  opened_at: number;
  first_paint_at: number;
  all_paint_at: number;
  ready_at: number;
  steps: { page_at: number; script_at: number; attached_at: number };
  screen_diff_cells: Record<string, number>;
  altered_diff_cells: Record<string, number> | null;
  webgl_contexts_max: number;
  webgl_contexts_lost: number;
}

type Cycle = Report & { relaunch: WindowReport; reopen: WindowReport };

function summarize(cycles: Cycle[]): Report {
  const windows = cycles.flatMap((c) => [c.relaunch, c.reopen]);
  const times = (kind: "relaunch" | "reopen", key: keyof WindowReport) =>
    cycles.map((c) => round((c[kind][key] as number) - c[kind].opened_at, 1));
  const first = times("relaunch", "first_paint_at");
  const step = (at: (report: WindowReport) => number) =>
    percentile(
      cycles.map(({ relaunch }) => round(at(relaunch) - relaunch.opened_at, 1)),
      50,
    );
  const reopened = times("reopen", "first_paint_at");
  const byFixture: Record<string, number> = {};
  for (const w of windows)
    for (const [name, count] of Object.entries(w.screen_diff_cells))
      byFixture[name] = (byFixture[name] ?? 0) + count;
  const altered = windows.flatMap((w) =>
    Object.entries(w.altered_diff_cells ?? {}),
  );
  if (altered.length === 0 || altered.some(([, count]) => count !== 1))
    throw new Error(
      `one changed cell was not found: ${JSON.stringify(altered)}`,
    );
  const { relaunch: _, reopen: __, ...environment } = cycles.at(-1) as Cycle;
  return {
    ...environment,
    cycles: cycles.length,
    // Killed and started again: from just before the process is created.
    first_paint_ms: first,
    first_paint_p50_ms: percentile(first, 50),
    first_paint_p95_ms: percentile(first, 95),
    first_paint_max_ms: percentile(first, 100),
    all_paint_p95_ms: percentile(times("relaunch", "all_paint_at"), 95),
    first_paint_samples: first.length,
    // Medians since the process was started, to see where the time goes.
    first_paint_steps_ms: {
      app_ready: step((r) => r.ready_at),
      page_created: step((r) => r.steps.page_at),
      script_started: step((r) => r.steps.script_at),
      terminals_attached: step((r) => r.steps.attached_at),
      painted: step((r) => r.first_paint_at),
    },
    // Window closed and opened again in a running app.
    reopen_first_paint_ms: reopened,
    reopen_first_paint_p95_ms: percentile(reopened, 95),
    screen_diff_cells: Object.values(byFixture).reduce((a, b) => a + b, 0),
    screen_diff_by_fixture: byFixture,
    screens_compared: windows.length * Object.keys(byFixture).length,
    altered_cell_detected: Object.fromEntries(altered),
    webgl_contexts_max: Math.max(...windows.map((w) => w.webgl_contexts_max)),
    webgl_contexts_lost: windows.reduce((n, w) => n + w.webgl_contexts_lost, 0),
  };
}

async function startFixture(
  engine: EngineClient,
  { name, program, print }: Program,
): Promise<Fixture> {
  const { terminal } = await engine.request<{ terminal: number }>("spawn", {
    program,
    cols: 120,
    rows: 40,
  });
  if (print) {
    const text = async () => {
      const { cells } = await engine.request<{ cells: [string][][] }>(
        "screen",
        { terminal },
      );
      return (cells[0] ?? []).map(([char]) => char).join("");
    };
    while (!(await text()).startsWith("ready")) await sleep(20);
    await engine.request("input", { terminal, data: print });
  }
  return { name, terminal };
}

const exited = (child: ChildProcess): Promise<void> =>
  new Promise((done) => {
    if (child.exitCode !== null || child.signalCode) done();
    else child.once("exit", () => done());
  });

/** Wait until every process of the app has ended. */
async function allGone(pids: number[]): Promise<void> {
  const alive = () =>
    pids.filter((pid) => {
      try {
        return process.kill(pid, 0);
      } catch {
        return false;
      }
    });
  for (let waited = 0; alive().length > 0; waited += 20) {
    if (waited > 5000)
      throw new Error(`processes still running: ${alive().join(" ")}`);
    await sleep(20);
  }
}

if (import.meta.main) {
  const { positionals, values } = parseArgs({
    allowPositionals: true,
    options: {
      out: { type: "string" },
      background: { type: "boolean" },
      variant: { type: "string" },
    },
  });
  const [name] = positionals;
  if (!name) throw new Error("usage: run.ts <scenario> [--out report.json]");
  const { background } = values;
  const variant = values.variant && JSON.parse(values.variant);
  const out = resolve(
    values.out ?? join(ROOT, `bench/results/dev/${name}.json`),
  );
  build();
  const report = await runScenario(name, { out, background, variant });
  console.log(`wrote ${out}`);
  const verdicts = judge(new Map([[name, [report]]]));
  console.log(table(verdicts));
  // The others are judged by the median of several runs. This one may not
  // fail a single time.
  if (MUST_SURVIVE.includes(name) && verdicts.some((v) => v.passes === false))
    process.exitCode = 1;
}
