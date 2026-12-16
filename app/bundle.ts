// Builds the app into app/dist/app. Run with plain Node.

import { rmSync } from "node:fs";
import { join } from "node:path";
import { build as bundle } from "rolldown";
import { build as buildPage } from "vite";

const here = import.meta.dirname;
const out = join(here, "dist/app");

// The generated protocol types import each other as `.js`.
const resolve = { extensionAlias: { ".js": [".ts", ".js"] } };

rmSync(out, { recursive: true, force: true });
await bundle([
  {
    input: join(here, "src/main/main.ts"),
    platform: "node",
    external: ["electron"],
    resolve,
    output: { file: join(out, "main.cjs"), format: "cjs" },
  },
  {
    // A sandboxed preload can load nothing, so it has to be one file.
    input: join(here, "src/preload/preload.ts"),
    platform: "browser",
    external: ["electron"],
    resolve,
    output: { file: join(out, "preload.cjs"), format: "cjs" },
  },
]);
await buildPage({
  configFile: false,
  logLevel: "warn",
  root: join(here, "src/renderer"),
  // Served as they are, with their licences beside them.
  publicDir: join(here, "assets"),
  build: {
    outDir: join(out, "renderer"),
    emptyOutDir: true,
    // Fonts and pictures stay files. The content policy has no `data:` fonts.
    assetsInlineLimit: 0,
    // Only this Chromium ever reads it.
    target: "esnext",
    // It would fetch, which the app's own scheme does not allow.
    modulePreload: false,
    rolldownOptions: {
      input: ["index.html", "crashed.html"].map((page) =>
        join(here, "src/renderer", page),
      ),
    },
  },
});
