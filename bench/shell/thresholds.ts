// What each number has to be, from the decision gate of the benchmark, and the
// table that compares a set of reports with it.

import type { Report } from "./run.ts";

export interface Threshold {
  id: string;
  what: string;
  /** Report it is in: a scenario, or a file of the engine benchmark. */
  report: string;
  key: string;
  /** Without a limit the number is only shown. */
  most?: number;
  least?: number;
}

/** Reports that must pass every single time, so their worst run counts. */
export const MUST_SURVIVE = ["extreme-colors"];

export const thresholds: Threshold[] = [
  row("B1", "engine memory, MB", "engine-screen", "engine_footprint_mb", 1000),
  row(
    "B2",
    "app memory, 300 sessions, MB",
    "parked300",
    "electron_total_mb",
    900,
  ),
  row("B2", "  its footprint", "parked300", "electron_footprint_mb"),
  // Was 350. Raised after the first official run, see bench/RESULTS.md.
  row("B2", "app memory, no session, MB", "idle", "electron_total_mb", 450),
  row("B2", "  its footprint", "idle", "electron_footprint_mb"),
  { ...row("B3", "flood, MB/s", "flood", "throughput_mb_s"), least: 20 },
  row("B3", "frame p95 in a flood, ms", "flood", "flood_frame_p95_ms", 18),
  row("B4", "frame p95, ms", "parked300", "frame_p95_ms", 18),
  row("B4", "frame p99, ms", "parked300", "frame_p99_ms", 33),
  row("B4", "dropped frames, %", "parked300", "dropped_frame_pct", 1),
  row("B5", "key to screen p50, ms", "latency", "input_latency_p50_ms", 25),
  row("B5", "key to screen p95, ms", "latency", "input_latency_p95_ms", 50),
  row("B6", "first paint p95, ms", "restart", "first_paint_p95_ms", 750),
  row("B6", "cells that differ", "restart", "screen_diff_cells", 0),
  row("B6", "sessions lost", "restart", "sessions_lost", 0),
  // Counted from after the first attach since the first official run, see
  // bench/RESULTS.md. The change from before it is shown without a limit.
  row(
    "B6",
    "engine memory, settled, %",
    "restart",
    "engine_footprint_settled_change_pct",
    5,
  ),
  row(
    "B6",
    "  with the first attach",
    "restart",
    "engine_footprint_change_pct",
  ),
  row("B7", "engine CPU idle, %", "engine-screen", "cpu_idle_pct", 1),
  row("B7", "engine CPU streaming, %", "engine-screen", "cpu_active_pct", 40),
  row("B8", "spawn p95, ms", "engine-screen", "spawn_p95_ms", 100),
  row("B8", "300 spawns, s", "engine-screen", "spawn_total_s", 30),
  {
    ...row("B10", "events per second", "sqlite", "sustained_events_per_sec"),
    least: 2000,
  },
  row("B10", "commit p99, ms", "sqlite", "p99_commit_ms", 25),
  row("X", "errors in xterm.js", "extreme-colors", "renderer_errors", 0),
  row("X", "cells with other text", "extreme-colors", "text_diff_cells", 0),
  // Not zero, because xterm.js loses a few in 10,000 even when all is well: see
  // "Two defects in xterm.js" in README.md. Without the guard it is about 80.
  row(
    "X",
    "characters not drawn, %",
    "extreme-colors",
    "characters_not_drawn_pct",
    1,
  ),
  row("X", "seconds until smooth", "extreme-colors", "recovery_s", 10),
  row(
    "X",
    "footprint growth, 2nd half, %",
    "extreme-colors",
    "memory_growth_pct",
    10,
  ),
  row("X", "  its footprint", "extreme-colors", "electron_footprint_mb"),
];

function row(
  id: string,
  what: string,
  report: string,
  key: string,
  most?: number,
): Threshold {
  return { id, what, report, key, ...(most === undefined ? {} : { most }) };
}

const median = (values: number[]): number => {
  const sorted = [...values].sort((a, b) => a - b);
  const half = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? (sorted[half] as number)
    : ((sorted[half - 1] as number) + (sorted[half] as number)) / 2;
};

export interface Verdict extends Threshold {
  /** Of all runs, or the highest for those that must always pass. */
  median: number;
  runs: number[];
  samples: number | null;
  /**
   * Exceptions thrown by xterm.js. A pane that threw stops drawing, and then
   * the window looks fast, so a report with any of them cannot pass.
   */
  renderer_errors: number;
  /** Null for a number without a limit. */
  passes: boolean | null;
}

/** The count behind one number, for those that have one. */
const SAMPLE_KEYS: [string, string][] = [
  ["frame_p", "frame_samples"],
  ["dropped_frame", "frame_samples"],
  ["flood_frame_p", "flood_frame_samples"],
  ["input_latency", "keystroke_samples"],
  ["first_paint", "first_paint_samples"],
  ["electron_total", "memory_samples"],
  ["screen_diff", "screens_compared"],
  ["spawn_p", "samples"],
  ["p99_commit", "samples"],
];

const samplesOf = (run: Report | undefined, key: string): number | null => {
  const name = SAMPLE_KEYS.find(([start]) => key.startsWith(start))?.[1];
  return ((name && run?.[name]) as number | undefined) ?? null;
};

/** One line per threshold that the reports have a number for. */
export function judge(reports: Map<string, Report[]>): Verdict[] {
  return thresholds.flatMap((threshold) => {
    const runs = reports.get(threshold.report) ?? [];
    const values = runs.map((run) => run[threshold.key]);
    if (values.length === 0) return [];
    if (!values.every((value) => typeof value === "number"))
      throw new Error(`${threshold.report} has no ${threshold.key}`);
    const middle = MUST_SURVIVE.includes(threshold.report)
      ? Math.max(...values)
      : median(values);
    // Memory may also shrink; a change counts in both directions.
    const size = threshold.key.endsWith("change_pct")
      ? Math.abs(middle)
      : middle;
    const errors = runs.map((run) => Number(run.renderer_errors ?? 0));
    const renderer_errors = Math.max(...errors);
    const { most, least } = threshold;
    const hasLimit = most !== undefined || least !== undefined;
    return [
      {
        ...threshold,
        median: middle,
        runs: values,
        samples: samplesOf(runs[0], threshold.key),
        renderer_errors,
        passes: hasLimit
          ? renderer_errors === 0 &&
            size <= (most ?? Number.POSITIVE_INFINITY) &&
            size >= (least ?? Number.NEGATIVE_INFINITY)
          : null,
      },
    ];
  });
}

function limit({ most, least }: Threshold): string {
  if (most !== undefined) return `<= ${most}`;
  return least === undefined ? "-" : `>= ${least}`;
}

export function table(verdicts: Verdict[]): string {
  const rows = verdicts.map((v) => [
    v.passes === null ? "" : v.passes ? "pass" : "MISS",
    v.id,
    v.what,
    String(v.median),
    limit(v),
    v.samples === null ? "-" : String(v.samples),
    `${v.report}.${v.key}`,
    v.renderer_errors > 0 ? `xterm.js threw ${v.renderer_errors} times` : "",
  ]);
  const all = [
    ["", "", "metric", "median", "limit", "samples", "key", ""],
    ...rows,
  ];
  const widths = (all[0] as string[]).map((_, i) =>
    Math.max(...all.map((cells) => (cells[i] as string).length)),
  );
  return all
    .map((cells) =>
      cells.map((c, i) => c.padEnd(widths[i] as number)).join("  "),
    )
    .join("\n");
}
