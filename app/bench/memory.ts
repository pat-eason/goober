// Memory of the whole app, from two sources that count differently.
//
// getAppMetrics: resident size per process. Pages that processes share, such
//   as the Electron framework, are counted once for each of them. Compressed
//   memory and memory owned by the GPU driver are missing.
// footprint: what the system charges each process and what Activity Monitor
//   shows. Counts shared clean pages for nobody.

import { execFile, execFileSync } from "node:child_process";
import { readFileSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { promisify } from "node:util";
import { app } from "electron";
import { percentile, round } from "./shared.ts";

const MB = 1_000_000;
const SAMPLE_MS = 1000;

/** The load is settled by then, and it is the state the threshold is about. */
const LAST_SAMPLES = 10;

const total = (metrics: Electron.ProcessMetric[]) =>
  metrics.reduce((sum, m) => sum + m.memory.workingSetSize * 1024, 0) / MB;

const FOOTPRINT_EVERY_MS = 10_000;

const sumMb = (footprints: Map<number, number>) =>
  round([...footprints.values()].reduce((a, b) => a + b, 0) / MB, 1);

export class MemoryWatch {
  readonly #scratch: string;
  readonly #samples: number[] = [];
  readonly #timers: NodeJS.Timeout[];
  /** One after the other, because each takes a while. */
  #timeline: Promise<number[]> = Promise.resolve([]);

  constructor(scratch: string, followFootprint: boolean) {
    this.#scratch = scratch;
    app.getAppMetrics(); // CPU use is counted from the previous call.
    this.#timers = [
      setInterval(
        () => this.#samples.push(total(app.getAppMetrics())),
        SAMPLE_MS,
      ),
    ];
    if (!followFootprint) return;
    this.#timers.push(
      setInterval(() => {
        this.#timeline = this.#timeline.then(async (timeline) => {
          const pids = app.getAppMetrics().map((m) => m.pid);
          return [...timeline, sumMb(await footprint(pids, scratch))];
        });
      }, FOOTPRINT_EVERY_MS),
    );
  }

  /** Read everything once more, with the load still running. */
  async stop(): Promise<Record<string, unknown>> {
    for (const timer of this.#timers) clearInterval(timer);
    const timeline = await this.#timeline;
    const metrics = app.getAppMetrics();
    this.#samples.push(total(metrics));
    const pids = metrics.map((m) => m.pid);
    const footprints = await footprint(pids, this.#scratch);
    const last = this.#samples.slice(-LAST_SAMPLES);
    return {
      ...(timeline.length > 0 ? growth([...timeline, sumMb(footprints)]) : {}),
      electron_total_mb: round(percentile(last, 50), 1),
      electron_total_max_mb: round(Math.max(...this.#samples), 1),
      electron_footprint_mb: sumMb(footprints),
      memory_samples: last.length,
      electron_processes: metrics.map((m) => ({
        type: m.name ?? m.type,
        working_set_mb: round((m.memory.workingSetSize * 1024) / MB, 1),
        footprint_mb: round((footprints.get(m.pid) ?? 0) / MB, 1),
        cpu_pct: round(m.cpu.percentCPUUsage, 1),
      })),
      // Helpers that the app started and getAppMetrics does not know about.
      processes_not_in_metrics: descendants(process.pid).filter(
        (p) => !pids.includes(p.pid) && p.command !== "ps",
      ),
    };
  }
}

/** How much more it is at the end than half-way, when all caches are full. */
function growth(timeline: number[]): Record<string, unknown> {
  const half = timeline[Math.floor((timeline.length - 1) / 2)] as number;
  const end = timeline.at(-1) as number;
  return {
    footprint_timeline_mb: timeline,
    memory_growth_pct: round(100 * (end / half - 1), 1),
  };
}

async function footprint(
  pids: number[],
  scratch: string,
): Promise<Map<number, number>> {
  const file = join(scratch, "electron-footprint.json");
  await promisify(execFile)("/usr/bin/footprint", [
    ...pids.flatMap((pid) => ["-p", String(pid)]),
    "-j",
    file,
  ]);
  const report = JSON.parse(readFileSync(file, "utf8"));
  rmSync(file);
  const found = new Map<number, number>(
    report.processes.map(
      (p: { pid: number; auxiliary: { phys_footprint: number } }) => [
        p.pid,
        p.auxiliary.phys_footprint,
      ],
    ),
  );
  const missing = pids.filter((pid) => !found.has(pid));
  if (missing.length > 0) throw new Error("footprint missed a process");
  return found;
}

interface Process {
  pid: number;
  rss_mb: number;
  command: string;
}

/** Only ids, sizes and program names. Never arguments or environments. */
function descendants(root: number): Process[] {
  const lines = execFileSync("/bin/ps", ["-A", "-o", "pid=,ppid=,rss=,comm="], {
    encoding: "utf8",
  }).split("\n");
  const all = lines.flatMap((line) => {
    const match = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/.exec(line);
    if (!match) return [];
    const [, pid, parent, rss, command] = match as unknown as string[];
    return [
      {
        pid: Number(pid),
        parent: Number(parent),
        rss_mb: round((Number(rss) * 1024) / MB, 1),
        command: basename(command as string),
      },
    ];
  });
  const found: Process[] = [];
  const queue = [root];
  for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
    for (const { parent, ...child } of all) {
      if (parent !== id) continue;
      found.push(child);
      queue.push(child.pid);
    }
  }
  return found;
}
