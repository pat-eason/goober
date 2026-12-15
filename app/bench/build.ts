// Bundles the benchmark app into app/dist/bench. Run with plain Node.

import { copyFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { build } from "rolldown";

const here = import.meta.dirname;
const out = join(here, "../dist/bench");
const require = createRequire(import.meta.url);

// Changes the packaged program, so that a second build is a different one.
const id = JSON.stringify(process.env.BENCH_BUILD_ID ?? "dev");

rmSync(out, { recursive: true, force: true });
await build([
  {
    input: join(here, "main.ts"),
    platform: "node",
    external: ["electron"],
    output: { file: join(out, "main.js"), format: "cjs", banner: `// ${id}` },
  },
  {
    input: join(here, "preload.ts"),
    platform: "node",
    external: ["electron"],
    output: { file: join(out, "preload.js"), format: "cjs" },
  },
  {
    input: join(here, "renderer/renderer.ts"),
    platform: "browser",
    output: { file: join(out, "renderer.js"), format: "esm", minify: false },
  },
]);
copyFileSync(join(here, "renderer/index.html"), join(out, "index.html"));
copyFileSync(
  require.resolve("@xterm/xterm/css/xterm.css"),
  join(out, "xterm.css"),
);
writeFileSync(
  join(out, "package.json"),
  `${JSON.stringify({ name: "goober-bench", version: "0.0.0", main: "main.js" })}\n`,
);
