// The whole benchmark, engine and app: `pnpm bench:all`. See README.md.

import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import type { Scenario } from "../../app/bench/shared.ts";
import { build, type Options, type Report, runScenario } from "./run.ts";
import { judge, table } from "./thresholds.ts";

const ROOT = resolve(import.meta.dirname, "../..");
const ENGINE = join(ROOT, "target/release/engine-bench");

const { values } = parseArgs({
  options: {
    runs: { type: "string", default: "3" },
    out: { type: "string", default: join(ROOT, "bench/results") },
    /** Every step, with short loads. To check the tools, not the product. */
    quick: { type: "boolean", default: false },
    /** Leave the keyboard to the user. The numbers are not official. */
    background: { type: "boolean", default: false },
  },
});
const { quick, background } = values;
const out = resolve(values.out);

const engineRun = (grid: string, seconds: number) => [
  "run",
  `--grid=${grid}`,
  `--duration=${quick ? 5 : seconds}`,
  `--idle-duration=${quick ? 5 : 60}`,
];
/** The first one has run for 10 minutes when its memory is measured. */
const engineSteps: [string, string[]][] = [
  ["engine-screen", engineRun("screen", 540)],
  ["engine-alacritty2000", engineRun("alacritty2000", 60)],
  ["engine-none", engineRun("none", 60)],
  ["sqlite", ["sqlite", "--events-per-sec=5000", "--seconds=20"]],
];
const appSteps = ["idle", "parked300", "flood", "latency", "restart"];

/** Same load with 512 colours instead of 16 million. Explains, never decides. */
const explain = ["parked300", "flood", "latency"];

const shorter = (s: Scenario): Scenario => ({
  ...s,
  load_seconds: Math.min(s.load_seconds, 10),
});

async function app(name: string, file: string, options: Options = {}) {
  for (let attempt = 1; ; attempt++) {
    try {
      const report = await runScenario(name, {
        ...options,
        background,
        ...(quick ? { change: shorter } : {}),
      });
      if (!background && !report.focused)
        throw new Error("another app took the focus during the run");
      writeFileSync(file, `${JSON.stringify(report, null, 2)}\n`);
      return report;
    } catch (err) {
      console.error(`${name}: ${(err as Error).message}`);
      if (attempt === 3) throw err;
      console.error(`${name}: trying again`);
    }
  }
}

// A display that goes to sleep during the engine steps would cover the window
// of the next one. This ends by itself when this process does.
spawn("/usr/bin/caffeinate", ["-d", "-i", "-w", String(process.pid)], {
  stdio: "ignore",
}).unref();

mkdirSync(out, { recursive: true });
build();
const reports = new Map<string, Report[]>();
const keep = (name: string, report: Report) =>
  reports.set(name, [...(reports.get(name) ?? []), report]);

const runs = Number(values.runs);
for (let run = 1; run <= runs; run++) {
  const file = (name: string) => join(out, `${name}-${run}.json`);
  for (const [name, args] of engineSteps) {
    console.log(`run ${run} of ${runs}: ${name}`);
    execFileSync(ENGINE, [...args, "--json", file(name)], {
      stdio: ["ignore", "ignore", "inherit"],
    });
    keep(name, JSON.parse(readFileSync(file(name), "utf8")));
  }
  for (const name of appSteps) {
    console.log(`run ${run} of ${runs}: ${name} (do not touch the computer)`);
    keep(name, await app(name, file(name)));
  }
}

const explained = new Map<string, Report[]>();
for (const name of explain) {
  console.log(`few colours: ${name}`);
  const file = join(out, `${name}-few-colors.json`);
  const variant = { few_colors: true };
  explained.set(name, [await app(name, file, { variant })]);
}

const verdicts = judge(reports);
const explanation = judge(explained);
writeFileSync(
  join(out, "summary.json"),
  `${JSON.stringify({ runs, quick, background, verdicts, explanation }, null, 2)}\n`,
);
console.log(`\n${table(verdicts)}`);
console.log(`\nWith few colours, for explanation only:\n${table(explanation)}`);
console.log(`\nReports are in ${out}`);
