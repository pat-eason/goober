import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { expect, test } from "vitest";
import type { Report } from "../../bench/shell/run.ts";
import { judge } from "../../bench/shell/thresholds.ts";
import { FrameReader } from "./engine-client.ts";
import { percentile } from "./shared.ts";

const ROOT = join(import.meta.dirname, "../..");

function frame(kind: number, payload: Buffer): Buffer {
  const head = Buffer.alloc(5);
  head.writeUInt32BE(payload.length, 0);
  head[4] = kind;
  return Buffer.concat([head, payload]);
}

const output = (terminal: number, text: string): Buffer => {
  const id = Buffer.alloc(4);
  id.writeUInt32BE(terminal, 0);
  return frame(2, Buffer.concat([id, Buffer.from(text)]));
};

test("frames are the same however the stream is cut up", () => {
  const stream = Buffer.concat([
    frame(1, Buffer.from('{"id":1}')),
    output(7, "hello"),
    output(7, ""),
    output(258, "world"),
    frame(1, Buffer.from('{"id":2}')),
  ]);
  for (const size of [1, 2, 3, 5, 9, 11, stream.length]) {
    const control: string[] = [];
    const text: Record<number, string> = {};
    const reader = new FrameReader(
      (json) => control.push(json),
      (terminal, bytes) => {
        text[terminal] = (text[terminal] ?? "") + Buffer.from(bytes).toString();
      },
    );
    for (let at = 0; at < stream.length; at += size)
      reader.push(stream.subarray(at, at + size));
    expect(control).toEqual(['{"id":1}', '{"id":2}']);
    expect(text).toEqual({ 7: "hello", 258: "world" });
  }
});

test("an unknown or oversize frame is refused", () => {
  const read = (bytes: Buffer) =>
    new FrameReader(
      () => {},
      () => {},
    ).push(bytes);
  expect(() => read(frame(9, Buffer.alloc(1)))).toThrow("bad frame");
  const huge = Buffer.from([0x00, 0x50, 0x00, 0x00, 0x02]);
  expect(() => read(huge)).toThrow("bad output frame");
});

test("percentiles are values that were measured", () => {
  const values = Array.from({ length: 100 }, (_, i) => 100 - i);
  expect(percentile(values, 50)).toBe(50);
  expect(percentile(values, 95)).toBe(95);
  expect(percentile(values, 100)).toBe(100);
  expect(percentile([4], 95)).toBe(4);
  expect(() => percentile([], 95)).toThrow("no samples");
});

test("verdicts use the median and respect the direction of the limit", () => {
  const verdicts = judge(
    new Map([
      [
        "flood",
        [19, 30, 21].map((throughput_mb_s) => ({
          throughput_mb_s,
          flood_frame_p95_ms: 18.1,
          samples: 99,
        })),
      ],
    ]),
  );
  expect(verdicts.map((v) => [v.key, v.median, v.passes])).toEqual([
    ["throughput_mb_s", 21, true],
    ["flood_frame_p95_ms", 18.1, false],
  ]);
});

test("a report in which xterm.js failed cannot pass", () => {
  const good = { throughput_mb_s: 50, flood_frame_p95_ms: 9 };
  const broken = { ...good, renderer_errors: 3 };
  const passes = (report: Report) =>
    judge(new Map([["flood", [report]]])).map((v) => v.passes);
  expect(passes(good)).toEqual([true, true]);
  expect(passes(broken)).toEqual([false, false]);
});

test("the extreme load has to survive every run, not half of them", () => {
  const good = {
    renderer_errors: 0,
    text_diff_cells: 0,
    characters_not_drawn_pct: 0.1,
    recovery_s: 1,
    memory_growth_pct: 3,
    electron_footprint_mb: 1500,
  };
  const missed = (...reports: Report[]) =>
    judge(new Map([["extreme-colors", reports]]))
      .filter((v) => v.passes === false)
      .map((v) => v.key);
  expect(missed(good, good, good)).toEqual([]);
  expect(missed(good, { ...good, characters_not_drawn_pct: 80 }, good)).toEqual(
    ["characters_not_drawn_pct"],
  );
  expect(missed(good, { ...good, recovery_s: 12 })).toEqual(["recovery_s"]);
  expect(missed(good, { ...good, memory_growth_pct: 40 })).toEqual([
    "memory_growth_pct",
  ]);
});

test("footprint is shown beside the memory that is judged", () => {
  const report = { electron_total_mb: 300, electron_footprint_mb: 9000 };
  const verdicts = judge(new Map([["idle", [report]]]));
  expect(verdicts.map((v) => [v.key, v.passes])).toEqual([
    ["electron_total_mb", true],
    ["electron_footprint_mb", null],
  ]);
});

test("production code cannot import the benchmark", () => {
  // A copy of the rules, and files that break them, away from the repository.
  const dir = mkdtempSync(join(tmpdir(), "gb-lint-"));
  const put = (path: string, code: string) => {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), code);
  };
  const use = (from: string) => `import { x } from "${from}";\nx();\n`;
  try {
    const config = JSON.parse(readFileSync(join(ROOT, "biome.json"), "utf8"));
    put("biome.json", JSON.stringify({ ...config, vcs: { enabled: false } }));
    put("app/src/bad.ts", use("../bench/shared.ts"));
    put("packages/protocol/src/bad.ts", use("../../../app/bench/shared.ts"));
    put("app/src/fine.ts", use("./workbench.ts"));
    put("app/bench/renderer/fine.ts", use("../../bench/shared.ts"));
    const { stdout } = spawnSync(
      join(ROOT, "node_modules/.bin/biome"),
      ["lint", "--reporter=json", "."],
      { cwd: dir, encoding: "utf8" },
    );
    const { diagnostics } = JSON.parse(stdout) as {
      diagnostics: { category: string; location: { path: string } }[];
    };
    const refused = diagnostics
      .filter((d) => d.category === "lint/style/noRestrictedImports")
      .map((d) => d.location.path);
    expect(refused.sort()).toEqual([
      "app/src/bad.ts",
      "packages/protocol/src/bad.ts",
    ]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});
