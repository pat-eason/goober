// Builds the app. Run with plain Node.
//
//   node bundle.ts                  into dist/app, for development
//   node bundle.ts release DIR      into DIR/app, to be packaged
//   node bundle.ts test DIR         the same, for tests of a packaged app
//
// The last two differ from the first in one file, see src/main/variant. They
// need GOOBER_ENGINE_BUILD, which tells their engine from another. They also
// write down which packages went into the build, for its licences.

import { rmSync, writeFileSync } from "node:fs";
import { join, resolve as resolvePath } from "node:path";
import { build as bundle } from "rolldown";
import { build as buildPage } from "vite";
import manifest from "./package.json" with { type: "json" };

const here = import.meta.dirname;
const [variant = "development", into = "dist"] = process.argv.slice(2);
if (!["development", "release", "test"].includes(variant))
  throw new Error(`there is no variant ${variant}`);
const packaged = variant !== "development";
const dir = resolvePath(here, into);
const out = join(dir, "app");

// The generated protocol types import each other as `.js`.
const extensionAlias = { ".js": [".ts", ".js"] };
const alias: Record<string, string> = packaged
  ? {
      "./variant/development.ts": join(here, `src/main/variant/${variant}.ts`),
    }
  : {};

const engineBuild = process.env.GOOBER_ENGINE_BUILD;
if (packaged && !engineBuild) throw new Error("GOOBER_ENGINE_BUILD is not set");

rmSync(out, { recursive: true, force: true });
const programs = await bundle([
  {
    input: join(here, "src/main/main.ts"),
    platform: "node",
    external: ["electron"],
    resolve: { extensionAlias, alias },
    transform: {
      define: { GOOBER_ENGINE_BUILD: JSON.stringify(engineBuild ?? "") },
    },
    output: { file: join(out, "main.cjs"), format: "cjs" },
  },
  {
    // A sandboxed preload can load nothing, so it has to be one file.
    input: join(here, "src/preload/preload.ts"),
    platform: "browser",
    external: ["electron"],
    resolve: { extensionAlias },
    output: { file: join(out, "preload.cjs"), format: "cjs" },
  },
]);
const page = await buildPage({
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

interface Output {
  output: readonly { moduleIds?: readonly string[] }[];
}

/** The directories of everything in the build that is not from here. */
function packages(outputs: readonly Output[]): string[] {
  const found = outputs
    .flatMap(({ output }) => output)
    .flatMap(({ moduleIds = [] }) => moduleIds)
    .map((id) => /^\0?(.*\/node_modules\/(?:@[^/]+\/)?[^/]+)/.exec(id)?.[1])
    .filter((each) => each !== undefined);
  return [...new Set(found)].sort();
}

if (packaged) {
  const about = {
    name: "goober",
    version: manifest.version,
    main: "main.cjs",
  };
  writeFileSync(join(out, "package.json"), `${JSON.stringify(about)}\n`);
  const outputs = [...programs, page].flat() as readonly Output[];
  writeFileSync(join(dir, "packages.json"), JSON.stringify(packages(outputs)));
}
