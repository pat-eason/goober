import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { build } from "rolldown";

const APP = join(import.meta.dirname, "..");

export default async function setup(): Promise<void> {
  // Testing against an old engine is an easy mistake to make.
  const cargo = (...args: string[]) =>
    execFileSync(
      "cargo",
      ["build", "--quiet", "-p", "goober-engine", ...args],
      {
        cwd: join(APP, ".."),
        stdio: "inherit",
      },
    );
  cargo();
  // The one with scripted providers, which never asks for the Keychain. In a
  // directory of its own, because the two have the same name.
  cargo(
    "--features",
    "test-providers",
    "--target-dir",
    "target/test-providers",
  );
  await build({
    input: join(APP, "e2e/levels.ts"),
    platform: "node",
    external: ["electron"],
    output: { file: join(APP, "dist/e2e/levels.cjs"), format: "cjs" },
  });
}
