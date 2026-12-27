// Programs that stand in for the coding tools, for tests of what the app says
// about them. They are those of the engine's own tests. The shell of a test finds
// these and nothing that is installed: see PROGRAMS in goober.ts.

import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Runnable } from "../src/renderer/tools/names.ts";
import { PROGRAMS } from "./goober.ts";
import { placeStandIn } from "./made-once.ts";
import type { Workspace } from "./workspace.ts";

/** The home folder of the user of an app, and what they have installed there. */
export class Installed {
  readonly home: string;

  constructor(ws: Workspace) {
    this.home = join(ws.goober.dir, "home");
  }

  /** What the login shell also does before it is ready. */
  async shell(more: string): Promise<void> {
    await writeFile(join(this.home, ".zprofile"), `${PROGRAMS}${more}\n`);
  }

  /** Where the shell finds a tool. */
  place(tool: Runnable): string {
    return join(this.home, "bin", tool);
  }

  /** Install one, or another version of it. Without a place, for the shell. */
  async install(
    tool: Runnable,
    { version, at = this.place(tool) }: { version?: string; at?: string } = {},
  ): Promise<string> {
    await mkdir(this.home, { recursive: true });
    if (version !== undefined)
      await writeFile(join(this.home, `${tool}-version`), `${version}\n`);
    await placeStandIn(tool, at);
    return at;
  }

  async remove(path: string): Promise<void> {
    await rm(path);
  }

  /** How often anything asked a tool for its version. */
  async asked(): Promise<number> {
    const path = join(this.home, "asked-version");
    const text = await readFile(path, "utf8").catch(() => "");
    return text.split("\n").length - 1;
  }
}
