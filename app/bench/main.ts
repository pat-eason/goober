// Entry point of the benchmark app. Throwaway: nothing in production code may
// import from this directory (see biome.json).

import { mkdirSync, readFileSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { app } from "electron";
import { runNotificationProbe } from "./probe.ts";
import { BenchSession } from "./session.ts";
import { registerScheme, serveFiles } from "./window.ts";

const option = (name: string): string | undefined => {
  const at = process.argv.indexOf(name);
  return at < 0 ? undefined : process.argv[at + 1];
};

function stop(message: string): never {
  console.error(`bench: ${message}`);
  process.exit(2);
}

for (const name of ["remote-debugging-port", "remote-debugging-pipe"])
  if (app.commandLine.hasSwitch(name)) stop(`--${name} is not allowed`);

// Proves that a packaged build starts, without opening a window or asking
// macOS for anything. See scripts/probe-notification.sh.
if (process.argv.includes("--check-launch")) {
  console.log(`launch ok: electron ${process.versions.electron}`);
  process.exit(0);
}

// Chromium keeps its profile here. Never in the user's Library.
const dataDir = process.env.GOOBER_DATA_DIR;
if (!dataDir) stop("GOOBER_DATA_DIR is not set");
mkdirSync(dataDir, { recursive: true });
if (!realpathSync(dataDir).startsWith(realpathSync(tmpdir()) + sep))
  stop("GOOBER_DATA_DIR must be a temporary directory");
app.setPath("userData", join(dataDir, "electron"));
// Chromium would otherwise use the login Keychain for its own key.
app.commandLine.appendSwitch("use-mock-keychain");

registerScheme();
app.on("window-all-closed", () => {});
function crash(err: Error): void {
  console.error(`bench: FAILED: ${err.message}`);
  app.exit(1);
}
process.on("uncaughtException", crash);
process.on("unhandledRejection", crash);

const plan = option("--bench");
const probe = option("--probe-notification");
async function start(): Promise<void> {
  await app.whenReady();
  serveFiles((path) => readFileSync(path));
  if (plan) await BenchSession.start(plan);
  else if (probe) runNotificationProbe(probe);
  else stop("use --bench <plan.json>; see bench/shell/README.md");
}
start().catch(crash);
