// Puts the stage into app/dist/stage: the built app, with another page in it.
// Run after app/bundle.ts, with plain Node. See stage.ts.

import { cpSync, rmSync } from "node:fs";
import { join } from "node:path";
import { build } from "vite";

const here = import.meta.dirname;
const dist = join(here, "../../dist");
const out = join(dist, "stage");

rmSync(out, { recursive: true, force: true });
for (const file of ["main.cjs", "preload.cjs"])
  cpSync(join(dist, "app", file), join(out, file));
await build({
  configFile: false,
  logLevel: "warn",
  root: here,
  publicDir: join(here, "../../assets"),
  build: {
    outDir: join(out, "renderer"),
    emptyOutDir: true,
    assetsInlineLimit: 0,
    target: "esnext",
    modulePreload: false,
    // So that an error says where it was.
    minify: false,
  },
});
