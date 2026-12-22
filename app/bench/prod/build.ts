// Puts the pages for tests beside the built app, each as the app with another
// page in it. Run after app/bundle.ts, with plain Node.
//
//   dist/stage       terminals and nothing else: see stage.ts
//   dist/stand-ins   the whole app, with kinds of tabs that it doesn't have yet,
//                    and with a file that is one to type into: see
//                    src/renderer/workarea/testing/stand-ins.tsx

import { cpSync, rmSync } from "node:fs";
import { join } from "node:path";
import { build, type Plugin } from "vite";

const here = import.meta.dirname;
const dist = join(here, "../../dist");
const pages = {
  stage: here,
  "stand-ins": join(here, "../../src/renderer/workarea/testing"),
};

/** A kind is there once, so the stand-in of a file comes in place of the real one. */
const REAL_FILE = join(here, "../../src/renderer/workarea/kinds/file.tsx");
const withoutFile: Plugin = {
  name: "without-file",
  load: (id) => (id === REAL_FILE ? "export {};" : undefined),
};

for (const [name, root] of Object.entries(pages)) {
  const out = join(dist, name);
  rmSync(out, { recursive: true, force: true });
  for (const file of ["main.cjs", "preload.cjs"])
    cpSync(join(dist, "app", file), join(out, file));
  await build({
    configFile: false,
    logLevel: "warn",
    root,
    plugins: [withoutFile],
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
}
