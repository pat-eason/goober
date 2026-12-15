// Proves that each number measures what it says: slow one thing down on
// purpose, see the number move by about that much, take it away again.
//
//   node bench/shell/calibrate.ts [--background]

import type { Perturb, Scenario } from "../../app/bench/shared.ts";
import { build, type Report, runScenario } from "./run.ts";

const background = process.argv.includes("--background");
let failed = false;

const short = (scenario: Scenario): Scenario => ({
  ...scenario,
  load_seconds: 8,
  keystrokes: 40,
});

const load = (perturb?: Perturb, change = short) =>
  runScenario("smoke", {
    background,
    change,
    variant: { few_colors: true },
    ...(perturb ? { perturb } : {}),
  });

const restart = (perturb?: Perturb) =>
  runScenario("restart", {
    background,
    change: (scenario) => ({ ...scenario, cycles: 5 }),
    ...(perturb ? { perturb } : {}),
  });

function expect(
  what: string,
  key: string,
  [before, during, after]: [Report, Report, Report],
  moved: (before: number, during: number) => boolean,
): void {
  const [a, b, c] = [before, during, after].map((r) => Number(r[key])) as [
    number,
    number,
    number,
  ];
  const ok = moved(a, b) && !moved(a, c);
  if (!ok) failed = true;
  console.log(`${ok ? "ok  " : "FAIL"} ${what}: ${key} ${a} -> ${b} -> ${c}`);
}

build();
const before = await load();
const slow = await load({
  key_delay_ms: 40,
  credit_delay_ms: 50,
  ballast_mb: 300,
});
const blocked = await load({ block_frame_ms: 60 }, (scenario) => ({
  ...short(scenario),
  panes: 2,
}));
const after = await load();

const slowed: [Report, Report, Report] = [before, slow, after];
const stalled: [Report, Report, Report] = [before, blocked, after];
const more = (by: number) => (a: number, b: number) => b > a + by;
const less = (by: number) => (a: number, b: number) => b < a - by;

expect("keys held 40 ms", "input_latency_p50_ms", slowed, more(30));
expect("credit held 50 ms", "throughput_mb_s", slowed, less(15));
// Two equal runs differ by up to about 50 MB, so not all of it has to show.
expect("300 MB allocated", "electron_total_mb", slowed, more(200));
expect("300 MB allocated", "electron_footprint_mb", slowed, more(200));
expect("every tenth frame 60 ms", "frame_p99_ms", stalled, more(40));
expect("every tenth frame 60 ms", "dropped_frame_pct", stalled, more(5));
expect("every tenth frame 60 ms", "long_tasks", stalled, more(20));
expect("4 fewer panes", "webgl_contexts_max", stalled, less(3));

const quick = await restart();
// Less than the whole delay shows up: the graphics process starts meanwhile.
const delayed = await restart({ attach_delay_ms: 600 });
const again = await restart();
const paint: [Report, Report, Report] = [quick, delayed, again];
expect("attach held 600 ms", "first_paint_p50_ms", paint, more(400));
expect("attach held 600 ms", "reopen_first_paint_p95_ms", paint, more(400));

const hidden = await load({ hide_window: true }).then(
  () => "FAIL a run with a hidden window was reported",
  () => "ok   a run with a hidden window fails",
);
console.log(hidden);
if (failed || hidden.startsWith("FAIL")) process.exit(1);
