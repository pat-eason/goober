import { execFileSync } from "node:child_process";
import { join } from "node:path";

/** Testing against an old engine is an easy mistake to make. */
export default function setup(): void {
  execFileSync("cargo", ["build", "--quiet", "-p", "goober-engine"], {
    cwd: join(import.meta.dirname, "../.."),
    stdio: "inherit",
  });
}
