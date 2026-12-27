// The stand-ins for the coding tools, as programs that a test can start.
//
// macOS looks at each program that was just written before it starts for the first
// time. While other things are being built that can take longer than an engine waits
// for a tool. So they are written once for all tests, looked at once, and every
// test gets the same file under another name.

import { execFile } from "node:child_process";
import {
  chmod,
  copyFile,
  link,
  mkdir,
  mkdtemp,
  readFile,
  rename,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { promisify } from "node:util";
import type { Runnable } from "../src/renderer/tools/names.ts";

const TESTS = join(import.meta.dirname, "../../crates/goober-engine/tests");
const MADE = join(import.meta.dirname, "../dist/e2e/stand-ins");

const WRITTEN: Record<Runnable, string> = {
  claude: join(TESTS, "agents/fake-tool.pl"),
  codex: join(TESTS, "codex/fake-codex.pl"),
};
const TOOLS: readonly Runnable[] = ["claude", "codex"];

const madeOf = (tool: Runnable) => join(MADE, tool);

/** Once before all tests. */
export async function makeStandIns(): Promise<void> {
  await rm(MADE, { recursive: true, force: true });
  await mkdir(MADE, { recursive: true });
  const home = await mkdtemp(join(tmpdir(), "gb-made-"));
  try {
    for (const tool of TOOLS) {
      const program = await readFile(WRITTEN[tool], "utf8");
      const at = madeOf(tool);
      // Each of them has a version of its own, so that both can be there.
      await writeFile(
        at,
        program.replaceAll("$home/version", `$home/${tool}-version`),
      );
      // Nobody can write into it: that would change it for every other test.
      await chmod(at, 0o555);
      await promisify(execFile)(at, ["--version"], {
        env: { HOME: home, PATH: "/usr/bin:/bin" },
      });
    }
  } finally {
    await rm(home, { recursive: true, force: true });
  }
}

/** Put one where a test wants it, in one go: Goober can look at any moment. */
export async function placeStandIn(tool: Runnable, at: string): Promise<void> {
  await mkdir(dirname(at), { recursive: true });
  const next = join(dirname(at), `.${basename(at)}.new`);
  // Another disk can't have the same file.
  await link(madeOf(tool), next).catch(() => copyFile(madeOf(tool), next));
  await rename(next, at);
  // Nothing happens when both names are of one file already.
  await rm(next, { force: true });
}
