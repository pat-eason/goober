// Memory of the whole app, from two sources that count differently.
//
// getAppMetrics: resident size per process. Pages that processes share, such
//   as the Electron framework, are counted once for each of them. Compressed
//   memory and memory owned by the GPU driver are missing.
// footprint: what the system charges each process and what Activity Monitor
//   shows. Counts shared clean pages for nobody.

import { execFileSync } from "node:child_process";
import { readFileSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { app } from "electron";
import { percentile, round } from "./shared.ts";

const MB = 1_000_000;
const SAMPLE_MS = 1000;

/** The load is settled by then, and it is the state the threshold is about. */
const LAST_SAMPLES = 10;

const total = (metrics: Electron.ProcessMetric[]) =>
  metrics.reduce((sum, m) => sum + m.memory.workingSetSize * 1024, 0) / MB;

export class MemoryWatch {
  readonly #samples: number[] = [];
  readonly #timer: NodeJS.Timeout;

  constructor() {
    app.getAppMetrics(); // CPU use is counted from the previous call.
    this.#timer = setInterval(
      () => this.#samples.push(total(app.getAppMetrics())),
      SAMPLE_MS,
    );
  }

  /** Read everything once more, with the load still running. */
  stop(scratch: string): Record<string, unknown> {
    clearInterval(this.#timer);
    const metrics = app.getAppMetrics();
    this.#samples.push(total(metrics));
    const pids = metrics.map((m) => m.pid);
    const footprints = footprint(pids, scratch);
    const last = this.#samples.slice(-LAST_SAMPLES);
    const sum = [...footprints.values()].reduce((a, b) => a + b, 0);
    return {
      electron_total_mb: round(percentile(last, 50), 1),
      electron_total_max_mb: round(Math.max(...this.#samples), 1),
      electron_footprint_mb: round(sum / MB, 1),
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

function footprint(pids: number[], scratch: string): Map<number, number> {
  const file = join(scratch, "electron-footprint.json");
  execFileSync(
    "/usr/bin/footprint",
    [...pids.flatMap((pid) => ["-p", String(pid)]), "-j", file],
    { stdio: "ignore" },
  );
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
