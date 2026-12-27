import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { build } from "rolldown";
import { makeStandIns } from "./made-once.ts";

const APP = join(import.meta.dirname, "..");

export default async function setup(): Promise<void> {
  // Testing against an old engine is an easy mistake to make.
  const cargo = (program: string, ...args: string[]) =>
    execFileSync("cargo", ["build", "--quiet", "-p", program, ...args], {
      cwd: join(APP, ".."),
      stdio: "inherit",
    });
  cargo("goober-engine");
  // The one with scripted providers, which never asks for the Keychain. In a
  // directory of its own, because the two have the same name.
  const apart = ["--target-dir", "target/test-providers"];
  cargo("goober-engine", "--features", "test-providers", ...apart);
  // What a coding tool reports with. An engine looks for it beside itself.
  cargo("goober-hook", ...apart);
  await makeStandIns();
  await build({
    input: join(APP, "e2e/levels.ts"),
    platform: "node",
    external: ["electron"],
    output: { file: join(APP, "dist/e2e/levels.cjs"), format: "cjs" },
  });
}
