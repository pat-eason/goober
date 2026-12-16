// The speed of the terminal pane that the app has, with the app's own main
// process and the real engine: `pnpm -C app bench:prod [scenario ...]`.
//
// The benchmark in bench/shell decided how to build this. Here is the same load
// on what was built. Every report goes to bench/results/prod-<scenario>.json,
// and the command fails when a number is over its limit. See "The pane of the
// app" in bench/shell/README.md.

import {
  type ChildProcess,
  execFile,
  execFileSync,
  spawn,
} from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { cpus, loadavg } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs, promisify } from "node:util";
import type { Versioned } from "@goober/protocol";
import {
  type ElectronApplication,
  _electron as electron,
  type Page,
} from "@playwright/test";
import { EngineClient } from "../../../scripts/lib/engine-client.ts";
import { epoch, percentile, round, sleep } from "../shared.ts";
import type { Plan, Started } from "./stage.ts";

const ROOT = resolve(import.meta.dirname, "../../..");
const ENGINE = join(ROOT, "target/release/goober-engine");
const LOADGEN = join(ROOT, "target/release/loadgen");
const STAGE = join(ROOT, "app/dist/stage/main.cjs");
const ELECTRON = createRequire(import.meta.url)("electron") as string;

const COLS = 120;
const ROWS = 40;
const STREAMS = 10;

type Report = Record<string, unknown>;
type Limit = [key: string, most: number, least?: number];

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    /** `{"no_guard":true}`: without the colour guard. It has to fail. */
    variant: { type: "string", default: "{}" },
    /** Terminals in all. The others print 2,000 lines and go quiet. */
    sessions: { type: "string", default: "300" },
    out: { type: "string" },
  },
});
const variant = JSON.parse(values.variant) as { no_guard?: boolean };
const sessions = Number(values.sessions);

/** An engine of its own with an app in front of it, in a new directory. */
class Bench {
  /** Short, because it holds a socket. Removed at the end. */
  readonly dir = mkdtempSync("/tmp/gb-prod-");
  app!: ElectronApplication;
  page!: Page;
  #enginePid: number | undefined;

  env(): Record<string, string> {
    return {
      HOME: join(this.dir, "home"),
      TMPDIR: process.env.TMPDIR ?? "/tmp",
      PATH: "/usr/bin:/bin",
      // Has no start-up files in that home.
      SHELL: "/bin/zsh",
      GOOBER_DATA_DIR: this.dir,
      GOOBER_ENGINE_BIN: ENGINE,
      GOOBER_WINDOW: "inactive",
    };
  }

  /** In front of everything without taking the keyboard, as large as it gets. */
  async launch(): Promise<void> {
    mkdirSync(join(this.dir, "home"), { recursive: true });
    for (const name of [".zshenv", ".zprofile", ".zshrc", ".zlogin"])
      writeFileSync(join(this.dir, "home", name), "");
    this.app = await electron.launch({
      executablePath: ELECTRON,
      args: [STAGE],
      env: this.env(),
    });
    this.page = await this.app.firstWindow();
    await this.page.waitForFunction(() => "stage" in window);
    await this.page.evaluate(
      () =>
        new Promise<void>((resolve) =>
          window.goober.onStatus(
            ({ state }) => state === "connected" && resolve(),
          ),
        ),
    );
    await this.app.evaluate(({ BrowserWindow, screen }) => {
      const [window] = BrowserWindow.getAllWindows();
      window?.setAlwaysOnTop(true);
      window?.setBounds(screen.getPrimaryDisplay().workArea);
      window?.setTitle("Goober benchmark (do not touch)");
      window?.showInactive();
    });
    await sleep(1000);
    // A window that is covered draws nothing, and its numbers mean nothing.
    await this.page.evaluate(() => {
      const look = () => {
        if (document.hidden) window.stage.errors.push("the window was hidden");
      };
      look();
      document.addEventListener("visibilitychange", look);
    });
    this.#enginePid = await this.#findEngine();
  }

  async #findEngine(): Promise<number> {
    const lock = join(this.dir, "run/lock");
    const { stdout } = await promisify(execFile)("/usr/sbin/lsof", [
      "-t",
      lock,
    ]);
    return Number(stdout.trim().split("\n")[0]);
  }

  async spawn(...argv: string[]): Promise<string> {
    const made = (await this.page.evaluate(
      (params) => window.stage.call("terminal.spawn", params),
      { argv, cols: COLS, rows: ROWS },
    )) as Versioned<{ id: string }>;
    return made.value.id;
  }

  /** The streaming ones first. They start at a Return and stop at the next. */
  async fill(count: number, rate: number, colors = "512"): Promise<string[]> {
    const ids: string[] = [];
    for (let seed = 0; seed < count; seed++)
      ids.push(
        await this.spawn(
          LOADGEN,
          `--seed=${seed}`,
          `--colors=${colors}`,
          "idle-fill",
          "--lines=2000",
          ...(seed < STREAMS ? [`--then-stream=${rate}`] : []),
        ),
      );
    return ids;
  }

  async mount(ids: string[]): Promise<number[]> {
    const { no_guard = false } = variant;
    const panes = await this.page.evaluate(
      ([ids, noGuard, cols, rows]) => {
        const fontSize = window.stage.sizeFor(cols, rows);
        return ids.map((id) => window.stage.mount(id, { fontSize, noGuard }));
      },
      [ids, no_guard, COLS, ROWS] as const,
    );
    for (const pane of panes)
      await this.page.evaluate(
        async ([pane, cols, rows]) => {
          await window.stage.quiet(pane);
          await window.stage.shape(pane, cols, rows);
        },
        [pane, COLS, ROWS] as const,
      );
    return panes;
  }

  /** Start the streams, or stop them. */
  async toggle(ids: string[]): Promise<void> {
    for (const id of ids.slice(0, STREAMS))
      await this.page.evaluate(
        (id) => window.stage.call("terminal.input", { id, data: "\r" }),
        id,
      );
  }

  async footprint(): Promise<number> {
    const pids = await this.app.evaluate(({ app }) =>
      app.getAppMetrics().map(({ pid }) => pid),
    );
    const file = join(this.dir, "footprint.json");
    await promisify(execFile)("/usr/bin/footprint", [
      ...pids.flatMap((pid) => ["-p", String(pid)]),
      "-j",
      file,
    ]);
    const { processes } = JSON.parse(readFileSync(file, "utf8")) as {
      processes: { auxiliary: { phys_footprint: number } }[];
    };
    const sum = processes.reduce(
      (sum, { auxiliary }) => sum + auxiliary.phys_footprint,
      0,
    );
    return round(sum / 1e6, 1);
  }

  /** What every report has. */
  async common(panes: number[]): Promise<Report> {
    const inPage = await this.page.evaluate((panes) => {
      const { stage } = window;
      const feeds = panes.map((pane) => stage.feed(pane));
      const sum = (key: "received" | "guardMs" | "activations") =>
        feeds.reduce((sum, feed) => sum + feed[key], 0);
      return {
        renderer_errors: stage.errors.length,
        renderer_error_first: stage.errors[0] ?? null,
        webgl_contexts_max: stage.contexts.max,
        gpu: stage.contexts.gpu,
        glyph_pixels: stage.graphics.pixels,
        glyph_renewals: stage.graphics.renewals,
        guard_activations: sum("activations"),
        guard_most_styles: Math.max(...feeds.map((feed) => feed.mostStyles)),
        guard_ms_per_mb: sum("guardMs") / (sum("received") / 1e6),
        most_waiting_bytes: Math.max(...feeds.map((feed) => feed.mostWaiting)),
      };
    }, panes);
    const display = await this.app.evaluate(({ screen, powerMonitor }) => ({
      display_hz: screen.getPrimaryDisplay().displayFrequency,
      display_scale: screen.getPrimaryDisplay().scaleFactor,
      on_battery: powerMonitor.isOnBatteryPower(),
      electron: process.versions.electron,
      chrome: process.versions.chrome,
    }));
    return {
      ...inPage,
      guard_ms_per_mb: round(inPage.guard_ms_per_mb),
      ...display,
      load_average: loadavg().map((n) => round(n, 2)),
    };
  }

  /** Characters that are not there in the picture, of those that should be. */
  async pictures(panes: number[]): Promise<Report> {
    let visible = 0;
    let missing = 0;
    for (const pane of panes) {
      const picture = await this.page.evaluate(
        (pane) => window.stage.picture(pane),
        pane,
      );
      visible += picture.visible;
      missing += picture.missing;
    }
    return {
      characters_checked: visible,
      characters_not_drawn: missing,
      characters_not_drawn_pct: round((100 * missing) / visible),
    };
  }

  async end(): Promise<void> {
    await this.app?.close().catch(() => {});
    await this.stopEngine();
    rmSync(this.dir, { recursive: true, force: true, maxRetries: 5 });
  }

  /** It ends its terminals first, which takes a moment with 300 of them. */
  async stopEngine(): Promise<void> {
    const pid = this.#enginePid;
    if (pid === undefined) return;
    const alive = () => {
      try {
        return process.kill(pid, 0);
      } catch {
        return false;
      }
    };
    if (alive()) process.kill(pid, "SIGTERM");
    for (let waited = 0; alive(); waited += 50) {
      if (waited > 30_000) throw new Error("the engine does not end");
      await sleep(50);
    }
  }
}

const SCENARIOS: Record<
  string,
  { limits: Limit[]; run: (bench: Bench) => Promise<Report> }
> = {
  /** B3: as much text as goes into one pane, with seven quiet ones beside it. */
  flood: {
    limits: [
      ["throughput_mb_s", Number.POSITIVE_INFINITY, 20],
      ["frame_p95_ms", 18],
    ],
    async run(bench) {
      const ids = await bench.fill(sessions, 1);
      const program = [LOADGEN, "--wait", "flood", "--mb=100"];
      const flood = await bench.spawn(...program);
      const panes = await bench.mount([...ids.slice(0, 7), flood]);
      const pane = panes.at(-1) as number;
      const { result, ...frames } = await bench.page.evaluate(
        (pane) => window.stage.frames(() => window.stage.flood(pane)),
        pane,
      );
      return { ...frames, ...result, ...(await bench.common([pane])) };
    },
  },

  /** B4, B5 and B9: keys and requests while 8 MB/s go into the window. */
  latency: {
    limits: [
      ["frame_p95_ms", 18],
      ["frame_p99_ms", 33],
      ["dropped_frame_pct", 1],
      ["input_latency_p50_ms", 25],
      ["input_latency_p95_ms", 50],
      ["control_rtt_p95_ms", 5],
    ],
    async run(bench) {
      const ids = await bench.fill(sessions, 1_142_858);
      const echo = await bench.spawn(LOADGEN, "echo");
      const panes = await bench.mount([...ids.slice(0, 7), echo]);
      const pane = panes.at(-1) as number;
      await bench.toggle(ids);
      await sleep(2000);
      const frames = bench.page.evaluate(() =>
        window.stage.frames(() => window.stage.roundTrips(25)),
      );
      const trips = roundTrips(bench.dir, 25);
      // If a key fails first, that is the error to show.
      for (const each of [frames, trips]) each.catch(() => {});
      await bench.page.evaluate((pane) => window.stage.focus(pane), pane);
      const times: number[] = [];
      for (let i = 0; i < 200; i++) {
        const char = String.fromCharCode(97 + (i % 26));
        const drawn = bench.page.evaluate(
          ([pane, char]) => window.stage.awaitKey(pane, char),
          [pane, char] as const,
        );
        // Two more round trips to the page, so that it listens by then.
        await bench.page.evaluate(() => {});
        await bench.app.evaluate(({ BrowserWindow }, keyCode) => {
          const contents = BrowserWindow.getAllWindows()[0]?.webContents;
          for (const type of ["keyDown", "char", "keyUp"] as const)
            contents?.sendInputEvent({ type, keyCode });
        }, char);
        times.push(await drawn);
        await sleep(20 + Math.random() * 60);
      }
      const { result, ...measured } = await frames;
      return {
        ...measured,
        ...(await trips),
        // The same from the page, where it waits for whatever is being drawn.
        ...result,
        input_latency_p50_ms: percentile(times, 50),
        input_latency_p95_ms: percentile(times, 95),
        input_latency_max_ms: percentile(times, 100),
        keystroke_samples: times.length,
        ...(await bench.pictures(panes)),
        ...(await bench.common(panes)),
      };
    },
  },

  /** A program that never uses a colour twice. It has to survive that. */
  "extreme-colors": {
    limits: [
      ["renderer_errors", 0],
      ["cells_other_text", 0],
      ["characters_not_drawn_pct", 1],
      ["recovery_s", 10],
      ["memory_growth_pct", 10],
    ],
    async run(bench) {
      const ids = await bench.fill(sessions, 1_000_000, "random");
      const panes = await bench.mount(ids.slice(0, 8));
      await bench.toggle(ids);
      await sleep(2000);
      const timeline: number[] = [];
      const loading = bench.page.evaluate(() =>
        window.stage.frames(
          () => new Promise((done) => setTimeout(done, 60_000)),
        ),
      );
      for (let i = 0; i < 6; i++) {
        await sleep(9_000);
        timeline.push(await bench.footprint());
      }
      const { result: _, ...frames } = await loading;
      await bench.toggle(ids);
      const recovered = await bench.page.evaluate(() =>
        window.stage.recovery(12),
      );
      let different = 0;
      for (const pane of panes)
        different += await bench.page.evaluate(
          (pane) => window.stage.compare(pane, false),
          pane,
        );
      const half = timeline[2] as number;
      return {
        colors: "random",
        ...frames,
        ...recovered,
        cells_other_text: different,
        ...(await bench.pictures(panes)),
        footprint_timeline_mb: timeline,
        electron_footprint_mb: timeline.at(-1),
        memory_growth_pct: round(
          100 * ((timeline.at(-1) as number) / half - 1),
          1,
        ),
        ...(await bench.common(panes)),
      };
    },
  },

  /**
   * Ten minutes of 900 new colours a second in every pane, all of them drawn.
   * The pictures are given up several times in that, and after each time it is
   * as it was at the start. The unit test of this name goes on for eight hours.
   */
  "colour-slow-drip": {
    limits: [
      ["renderer_errors", 0],
      // As in graphics.ts, and what one frame can add to that.
      ["most_glyph_pixels", 32 * 2 ** 20],
      ["characters_not_drawn", 0],
      ["memory_growth_pct", 10],
    ],
    async run(bench) {
      const idle = ["/bin/sh", "-c", "stty raw -echo; exec cat >/dev/null"];
      const ids: string[] = [];
      for (let i = 0; i < 8; i++) ids.push(await bench.spawn(...idle));
      const panes = await bench.mount(ids);
      const timeline: number[] = [];
      let most = 0;
      let activations = 0;
      const loaded: number[] = [];
      const minutes = 10;
      for (let minute = 0; minute < minutes; minute++) {
        const all = await Promise.all(
          panes.map((pane) =>
            bench.page.evaluate(
              ([pane, minute]) => window.stage.drip(pane, minute, 900),
              [pane, minute] as const,
            ),
          ),
        );
        most = Math.max(most, ...all.map((each) => each.most_pixels));
        activations += all.reduce((sum, each) => sum + each.activations, 0);
        // Drawing this fast leaves garbage behind faster than it is collected.
        // What counts is what is still there afterwards.
        loaded.push(await bench.footprint());
        await bench.page.requestGC();
        await sleep(2000);
        timeline.push(await bench.footprint());
        console.log(`minute ${minute + 1}: ${timeline.at(-1)} MB`);
      }
      // It goes up and down with the pictures, so the highest ones compare.
      const half = Math.max(...timeline.slice(0, minutes / 2));
      const end = Math.max(...timeline.slice(minutes / 2));
      return {
        simulated_minutes: minutes,
        new_colors_per_second_and_pane: 900,
        most_glyph_pixels: most,
        drip_guard_activations: activations,
        footprint_with_garbage_mb: loaded,
        footprint_timeline_mb: timeline,
        memory_growth_pct: round(100 * (end / half - 1), 1),
        ...(await bench.pictures(panes)),
        ...(await bench.common(panes)),
      };
    },
  },

  /** A megabyte, pasted into a program that prints it back. */
  paste: {
    limits: [["frame_p95_ms", 18]],
    async run(bench) {
      const echo = await bench.spawn(
        "/bin/sh",
        "-c",
        "stty raw -echo; exec cat",
      );
      const panes = await bench.mount([echo]);
      const pane = panes[0] as number;
      const { result, ...frames } = await bench.page.evaluate(
        (pane) =>
          window.stage.frames(() => window.stage.pasteLarge(pane, 1_000_000)),
        pane,
      );
      return { paste_ms: result, ...frames, ...(await bench.common(panes)) };
    },
  },

  /** B6: the app is killed and started again, with everything still running. */
  restart: {
    limits: [
      ["first_paint_p95_ms", 750],
      ["screen_diff_cells", 0],
      ["sessions_lost", 0],
      ["renderer_errors", 0],
    ],
    run: restarts,
  },
};

/** Round trips to the engine on a connection that has nothing else to do. */
async function roundTrips(dir: string, seconds: number): Promise<Report> {
  const engine = await EngineClient.connect(dir);
  const times: number[] = [];
  const end = performance.now() + seconds * 1000;
  while (performance.now() < end) {
    const start = performance.now();
    await engine.call("terminal.list", { limit: 1 });
    times.push(performance.now() - start);
    await sleep(20);
  }
  engine.close();
  return {
    control_rtt_p50_ms: percentile(times, 50),
    control_rtt_p95_ms: percentile(times, 95),
    control_rtt_p99_ms: percentile(times, 99),
    control_rtt_samples: times.length,
  };
}

const CYCLES = 20;

async function restarts(bench: Bench): Promise<Report> {
  const ids = await bench.fill(sessions, 1_000_000);
  const file = join(bench.dir, "home/report");
  const report = await bench.spawn(
    "/bin/sh",
    "-c",
    'stty raw -echo; exec cat >> "$HOME/report"',
  );
  await bench.toggle(ids);
  const plan: Plan = {
    // Those whose screens stay as they are, and three that go on.
    show: [...ids.slice(STREAMS, STREAMS + 5), ...ids.slice(0, 3)],
    quiet: 5,
    fontSize: await bench.page.evaluate(
      ([cols, rows]) => window.stage.sizeFor(cols, rows),
      [COLS, ROWS] as const,
    ),
    report,
  };
  // Shown once before, so that every start finds them in the size it gives them.
  await bench.page.evaluate(
    async ({ show, fontSize }) => {
      const panes = show.map((id) => window.stage.mount(id, { fontSize }));
      for (const pane of panes) await window.stage.painted(pane);
    },
    { show: plan.show, fontSize: plan.fontSize },
  );
  const common = await bench.common([]);
  await bench.page.evaluate(
    (about) => window.stage.call("profile.update", { about }),
    JSON.stringify(plan),
  );
  await bench.app.close();

  const starts: (Started & { launched_at: number })[] = [];
  let different = 0;
  for (let cycle = 0; cycle < CYCLES; cycle++) {
    // `cat` has the file open, so it is emptied and not replaced.
    writeFileSync(file, "");
    const launched_at = epoch();
    const app = spawn(ELECTRON, [STAGE], {
      env: bench.env(),
      stdio: "ignore",
    });
    const started = await waitForReport(file, app).finally(() => kill(app));
    starts.push({ launched_at, ...started });
    const before = starts[0]?.screens ?? [];
    for (const [i, screen] of started.screens.entries())
      different += differences(screen, before[i] ?? []);
    await sleep(500);
  }

  const engine = await EngineClient.connect(bench.dir);
  const left = (await engine.call("terminal.list", { limit: 400 })) as {
    items: { state: string }[];
  };
  engine.close();
  const running = left.items.filter(({ state }) => state === "running").length;
  const since = (at: (start: Started) => number) =>
    starts.map((start) => round(at(start) - start.launched_at, 1));
  const first = since(({ painted_at }) => Math.min(...painted_at));
  const median = (times: number[]) => percentile(times, 50);
  return {
    ...common,
    cycles: CYCLES,
    first_paint_ms: first,
    first_paint_p50_ms: median(first),
    first_paint_p95_ms: percentile(first, 95),
    first_paint_max_ms: percentile(first, 100),
    all_paint_p95_ms: percentile(
      since(({ painted_at }) => Math.max(...painted_at)),
      95,
    ),
    steps_ms: {
      page_created: since(({ page_at }) => page_at),
      script_started: since(({ script_at }) => script_at),
      connected: since(({ connected_at }) => connected_at),
      planned: since(({ planned_at }) => planned_at),
      attached: since(({ attached_at }) => Math.min(...attached_at)),
      painted: first,
    },
    screen_diff_cells: different,
    screens_compared: CYCLES * plan.quiet,
    sessions_lost: sessions + 1 - running,
    webgl_contexts_max: Math.max(...starts.map(({ contexts }) => contexts)),
    renderer_errors: starts.reduce((sum, { errors }) => sum + errors.length, 0),
    renderer_error_first: starts.flatMap(({ errors }) => errors)[0] ?? null,
  };
}

async function waitForReport(
  file: string,
  app: ChildProcess,
): Promise<Started> {
  for (let waited = 0; waited < 30_000; waited += 10) {
    const text = existsSync(file) ? readFileSync(file, "utf8") : "";
    if (text.endsWith("\n")) return JSON.parse(text) as Started;
    if (app.exitCode !== null) throw new Error("the app ended by itself");
    await sleep(10);
  }
  // It draws nothing then, and waits.
  throw new Error("the app did not report. Is the screen locked?");
}

async function kill(app: ChildProcess): Promise<void> {
  if (app.exitCode !== null || app.signalCode !== null) return;
  const ended = new Promise((done) => app.once("exit", done));
  app.kill("SIGKILL");
  await ended;
}

function differences(
  one: readonly unknown[][],
  other: readonly unknown[][],
): number {
  let count = 0;
  for (const [y, row] of one.entries())
    for (const [x, cell] of row.entries())
      if (JSON.stringify(cell) !== JSON.stringify(other[y]?.[x])) count += 1;
  return count;
}

function build(): void {
  const inherit = { cwd: ROOT, stdio: "inherit" } as const;
  const cargo = ["build", "--quiet", "--release"];
  execFileSync(
    "cargo",
    [...cargo, "-p", "goober-engine", "-p", "loadgen"],
    inherit,
  );
  for (const script of ["app/bundle.ts", "app/bench/prod/build.ts"])
    execFileSync(process.execPath, [script], inherit);
}

/** Says each limit, and whether all are kept. */
function judge(report: Report, limits: Limit[]): boolean {
  let passes = true;
  for (const [key, most, least = Number.NEGATIVE_INFINITY] of limits) {
    const value = report[key];
    const kept = typeof value === "number" && value <= most && value >= least;
    passes &&= kept;
    const limit = Number.isFinite(most) ? `<= ${most}` : `>= ${least}`;
    console.log(`  ${kept ? "pass" : "MISS"}  ${key}  ${value}  ${limit}`);
  }
  return passes;
}

const names = positionals.length > 0 ? positionals : Object.keys(SCENARIOS);
for (const name of names)
  if (!SCENARIOS[name]) throw new Error(`there is no scenario ${name}`);

// The display must not go to sleep. This ends by itself when this process does.
spawn("/usr/bin/caffeinate", ["-d", "-i", "-w", String(process.pid)], {
  stdio: "ignore",
}).unref();
build();
let passes = true;
for (const name of names) {
  const { limits, run } = SCENARIOS[name] as (typeof SCENARIOS)[string];
  const bench = new Bench();
  try {
    await bench.launch();
    const report = {
      scenario: name,
      measured_at: new Date().toISOString(),
      sessions,
      variant,
      cpu: cpus()[0]?.model,
      ...(await run(bench)),
    };
    const suffix = variant.no_guard ? "-no-guard" : "";
    const file =
      values.out ?? join(ROOT, `bench/results/prod-${name}${suffix}.json`);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
    console.log(`${name}${suffix}: ${file}`);
    if (!judge(report, limits)) passes = false;
  } finally {
    await bench.end();
  }
}
if (!passes) process.exitCode = 1;
