import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { build } from "rolldown";

const APP = join(import.meta.dirname, "..");

export default async function setup(): Promise<void> {
  // Testing against an old engine is an easy mistake to make.
  execFileSync("cargo", ["build", "--quiet", "-p", "goober-engine"], {
    cwd: join(APP, ".."),
    stdio: "inherit",
  });
  await build({
    input: join(APP, "e2e/levels.ts"),
    platform: "node",
    external: ["electron"],
    output: { file: join(APP, "dist/e2e/levels.cjs"), format: "cjs" },
  });
}
