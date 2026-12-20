// See scripts/test-package.sh. Everything here runs in a temporary directory,
// with a home that is made up, and stops only what it has started itself.

import assert from "node:assert/strict";
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import {
  closeSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  readSync,
  realpathSync,
  rmSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { system } from "../app/src/main/engine/diagnose.ts";
import { lockPath } from "../app/src/main/engine/run-dir.ts";
import { EngineClient } from "./lib/engine-client.ts";

const [app = ""] = process.argv.slice(2);
assert(
  app.endsWith("Goober Test.app"),
  "only the variant for tests is started",
);

/** Only ends a test that has failed. Nothing here measures speed. */
const PATIENCE = 120_000;

const wait = (time: number) =>
  new Promise((resolve) => setTimeout(resolve, time));

async function until<T>(
  what: string,
  look: () => T | undefined | Promise<T | undefined>,
): Promise<T> {
  for (const end = Date.now() + PATIENCE; Date.now() < end; ) {
    const found = await look();
    if (found !== undefined && found !== false) return found;
    await wait(100);
  }
  throw new Error(`timed out: ${what}`);
}

interface Started {
  process: ChildProcess;
  said(): string;
  /** Resolves when it has ended. */
  code: Promise<number | NodeJS.Signals | null>;
}

/** A place of its own for one test. */
class Place {
  readonly dir = realpathSync(mkdtempSync("/tmp/gb-pkg."));
  readonly data = join(this.dir, "data");
  readonly home = join(this.dir, "home");
  readonly #apps: Started[] = [];

  constructor() {
    mkdirSync(this.home);
    mkdirSync(this.data, { mode: 0o700 });
  }

  start(
    args: string[] = [],
    more: Record<string, string | undefined> = {},
    bundle = app,
  ): Started {
    const program = join(bundle, "Contents/MacOS/Goober Test");
    const env = {
      PATH: "/usr/bin:/bin",
      TMPDIR: process.env.TMPDIR ?? "/tmp",
      HOME: this.home,
      // What macOS itself goes by for an app.
      CFFIXED_USER_HOME: this.home,
      SHELL: "/bin/zsh",
      GOOBER_DATA_DIR: this.data,
      GOOBER_WINDOW: "hidden",
      ...more,
    };
    const started = spawn(program, args, {
      cwd: "/",
      env,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let said = "";
    for (const stream of [started.stdout, started.stderr])
      stream.setEncoding("utf8").on("data", (text: string) => {
        said += text;
      });
    const code = new Promise<number | NodeJS.Signals | null>((resolve) =>
      started.once("close", (code, signal) => resolve(code ?? signal)),
    );
    const one: Started = { process: started, said: () => said, code };
    this.#apps.push(one);
    return one;
  }

  /** Start it and wait until it is connected. */
  async connected(
    more: Record<string, string> = {},
    args: string[] = [],
  ): Promise<Started> {
    const one = this.start(args, more);
    await until("the app is connected", () => {
      if (one.process.exitCode !== null)
        throw new Error(`the app has ended: ${one.said()}`);
      return one.said().includes("connected to engine") || undefined;
    });
    return one;
  }

  /** As Command Q does. */
  async quit(one: Started): Promise<void> {
    one.process.kill("SIGTERM");
    await one.code;
  }

  /** Whoever holds the lock of this data directory. */
  async engine(): Promise<number | undefined> {
    const holders = await system.holders(lockPath(this.data));
    return holders?.length === 1 ? holders[0] : undefined;
  }

  async end(): Promise<void> {
    for (const { process: started, code } of this.#apps) {
      if (started.exitCode === null && started.signalCode === null)
        started.kill("SIGKILL");
      await code;
    }
    if (existsSync(lockPath(this.data))) {
      const pid = await this.engine();
      if (pid !== undefined) process.kill(pid, "SIGTERM");
      await until("the engine has ended", async () => {
        const holders = await system.holders(lockPath(this.data));
        return holders?.length === 0 || undefined;
      });
    }
    rmSync(this.dir, { recursive: true, force: true, maxRetries: 5 });
  }
}

const isRunning = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

const listening = async (pid: number): Promise<string> =>
  new Promise((resolve) => {
    const args = ["-nP", "-a", "-p", String(pid), "-iTCP", "-sTCP:LISTEN"];
    const lsof = spawn("/usr/sbin/lsof", args, { env: {} });
    let found = "";
    lsof.stdout.on("data", (text) => {
      found += text;
    });
    lsof.once("close", () => resolve(found));
  });

/** Files with this id in the real home. Names only, and nothing is opened. */
function tracesAtHome(): string[] {
  const library = join(homedir(), "Library");
  return [
    "Preferences",
    "Saved Application State",
    "Caches",
    "HTTPStorages",
    "WebKit",
    "Logs",
    "LaunchAgents",
  ].flatMap((folder) => {
    const at = join(library, folder);
    if (!existsSync(at)) return [];
    return readdirSync(at)
      .filter((name) => name.includes("app.goober.desktop.test"))
      .map((name) => `${folder}/${name}`);
  });
}

const tests: Record<string, (place: Place) => Promise<void>> = {
  async "it connects to its own engine, which outlives it"(place) {
    const engine = join(app, "Contents/Resources/bin/goober-engine");
    // Another one is named, and not taken.
    const one = await place.connected({ GOOBER_ENGINE_BIN: "/usr/bin/false" });
    assert(!one.said().includes("asked:"), one.said());
    const pid = await until("the engine", () => place.engine());
    const path = await new Promise<string>((resolve) => {
      let said = "";
      const ps = spawn("/bin/ps", ["-o", "comm=", "-p", String(pid)]);
      ps.stdout.on("data", (text) => {
        said += text;
      });
      ps.once("close", () => resolve(said.trim()));
    });
    assert.equal(path, engine);
    await place.quit(one);
    assert(isRunning(pid), "the engine ended with the app");
    // And the next one finds it.
    const again = await place.connected();
    assert.equal(await place.engine(), pid);
    assert(!again.said().includes("asked:"), again.said());
    assert.equal(await listening(again.process.pid ?? 0), "");
    assert.equal(await listening(pid), "");
    const agents = join(place.home, "Library/LaunchAgents");
    assert(!existsSync(agents) || readdirSync(agents).length === 0);
  },

  async "a debugger gets nowhere"(place) {
    for (const port of ["--remote-debugging-port=9222", "--inspect=9229"]) {
      const one = place.start([port]);
      let open = "";
      const { pid = 0 } = one.process;
      const watch = setInterval(async () => {
        open += await listening(pid);
      }, 50);
      assert.equal(await one.code, 2, `${port}: ${one.said()}`);
      clearInterval(watch);
      assert.equal(open, "", port);
      assert.match(one.said(), /is not allowed/);
      assert(!one.said().includes("Debugger listening"), one.said());
    }
    // It didn't come as far as making anything.
    assert.deepEqual(readdirSync(place.data), []);
  },

  async "it is no Node, and loads no code but its own"(place) {
    const script = join(place.dir, "script.cjs");
    const proof = join(place.dir, "ran");
    writeFileSync(
      script,
      `require("node:fs").writeFileSync(${JSON.stringify(proof)}, "");`,
    );
    const one = await place.connected(
      { ELECTRON_RUN_AS_NODE: "1", NODE_OPTIONS: `--require=${script}` },
      [script],
    );
    await place.quit(one);
    assert(!existsSync(proof), "a script of somebody else has run");
  },

  async "code that was changed doesn't start"(place) {
    const bundle = join(place.dir, "Goober Test.app");
    cpSync(app, bundle, { recursive: true, verbatimSymlinks: true });
    const archive = join(bundle, "Contents/Resources/app.asar");
    const text = "goober: ";
    const at = readFileSync(archive).indexOf(text);
    assert(at > 0);
    const file = openSync(archive, "r+");
    const was = Buffer.alloc(1);
    readSync(file, was, 0, 1, at);
    writeSync(file, "G", at);
    closeSync(file);
    const one = place.start([], {}, bundle);
    const code = await one.code;
    assert.notEqual(code, 0);
    assert.match(one.said(), /[Ii]ntegrity/);
    assert.deepEqual(readdirSync(place.data), []);

    // Nor code beside the archive, which Electron would take first.
    rmSync(archive);
    const loose = join(bundle, "Contents/Resources/app");
    const proof = join(place.dir, "ran");
    mkdirSync(loose);
    writeFileSync(join(loose, "package.json"), '{"main":"main.js"}');
    writeFileSync(
      join(loose, "main.js"),
      `require("node:fs").writeFileSync(${JSON.stringify(proof)}, ""); process.exit(0);`,
    );
    const other = place.start([], {}, bundle);
    await Promise.race([other.code, wait(10_000)]);
    assert(!existsSync(proof), "code beside the archive has run");
  },

  async "without a directory of its own it doesn't start"(place) {
    const none = place.start([], { GOOBER_DATA_DIR: undefined });
    assert.equal(await none.code, 2);
    assert.match(none.said(), /data_dir_required/);
    const real = join(homedir(), "Library/Goober Test");
    const live = place.start([], { GOOBER_DATA_DIR: real });
    assert.equal(await live.code, 2);
    assert.match(live.said(), /data_dir_is_live/);
    assert(!existsSync(real));
  },

  async "another build asks before it ends an engine"(place) {
    const first = await place.connected();
    const pid = await until("the engine", () => place.engine());
    const client = await EngineClient.connect(place.data);
    await client.call("terminal.spawn", {
      argv: ["/bin/cat"],
      cols: 80,
      rows: 24,
    });
    client.close();
    await place.quit(first);
    // As if the app had been replaced meanwhile.
    const note = join(place.data, "app/engine-build");
    const build = readFileSync(note, "utf8");
    assert.match(build, /^[0-9a-f]{64}$/);
    writeFileSync(note, "another");

    const second = await place.connected();
    assert.match(second.said(), /asked: The engine of another version/);
    assert.match(second.said(), /1 terminal is open in it/);
    assert.equal(await place.engine(), pid, "it ended without an answer");
    await place.quit(second);

    const third = await place.connected({ GOOBER_TEST_ANSWER: "restart" });
    assert.match(third.said(), /asked:/);
    const next = await until("the new engine", () => place.engine());
    assert.notEqual(next, pid);
    assert(!isRunning(pid));
    assert.equal(readFileSync(note, "utf8"), build);
    await place.quit(third);

    const fourth = await place.connected();
    assert(!fourth.said().includes("asked:"), fourth.said());
    assert.equal(await place.engine(), next);
  },
};

let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  const place = new Place();
  try {
    await test(place);
    console.log(`ok      ${name}`);
  } catch (error) {
    failed++;
    console.log(`FAILED  ${name}\n${(error as Error).stack}`);
  } finally {
    await place.end();
  }
}
// macOS keeps the settings of an app by its id, whatever home it is told. There
// are three of the window system in this one, which no other app reads.
spawnSync("/usr/bin/defaults", ["delete", "app.goober.desktop.test"], {
  stdio: "ignore",
});
const PREFERENCES = "Preferences/app.goober.desktop.test.plist";
const traces = tracesAtHome().filter((name) => name !== PREFERENCES);
if (traces.length > 0) {
  failed++;
  console.log(`FAILED  it leaves something in the real home: ${traces}`);
}
console.log(
  failed === 0 ? "test-package: ok" : `test-package: ${failed} failed`,
);
process.exit(failed === 0 ? 0 : 1);
