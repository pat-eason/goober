// Plays an engine that runs the app in one of its terminals. Like the real one
// it keeps its lock file open, and hangs up on everybody who descends from it
// without a word. Usage: fake-terminal.mjs [<electron> [argument...]]
//
// Without a program it runs none, and says when it is ready.
// The data directory is in GOOBER_DATA_DIR.

import { spawn } from "node:child_process";
import { mkdirSync, openSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";

const run = join(process.env.GOOBER_DATA_DIR, "run");
mkdirSync(run, { recursive: true, mode: 0o700 });
openSync(join(run, "lock"), "a", 0o600);
writeFileSync(join(run, "token"), "0".repeat(64), { mode: 0o600 });

const server = createServer((socket) => {
  socket.on("error", () => {});
  socket.destroy();
});
server.listen(join(run, "engine.sock"), () => {
  if (process.argv.length === 2) {
    console.log("ready");
    return;
  }
  // Through a shell, because that is what runs in a terminal.
  const shell = spawn(
    "/bin/sh",
    ["-c", '"$0" "$@"', ...process.argv.slice(2)],
    {
      stdio: "inherit",
    },
  );
  shell.once("exit", (code) => process.exit(code ?? 1));
});
