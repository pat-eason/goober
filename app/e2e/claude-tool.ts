// The coding tool that answers for a Claude plan, as a script that contacts nobody:
// the one of the engine's own tests. An engine that is built for tests looks for the
// tool nowhere until it is told where, and then only there. So no test finds one
// that is installed.

import {
  chmod,
  copyFile,
  mkdir,
  rename,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import type { ClaudePlanState, Method } from "@goober/protocol";
import type { Goober } from "./goober.ts";

const SCRIPT = join(
  import.meta.dirname,
  "../../crates/goober-engine/tests/fixtures/claude_plan/stand-in.sh",
);

/** What it prints about the sign-in, in the names of the real one. */
function statusOf({ sign_in, plan }: ClaudePlanState): string {
  if (sign_in === "unknown") return "Something else";
  if (sign_in === "none") return JSON.stringify({ loggedIn: false });
  const method = { key: "api_key", other: "third_party" } as const;
  return JSON.stringify({
    loggedIn: true,
    authMethod:
      sign_in === "key" || sign_in === "other" ? method[sign_in] : "claude.ai",
    apiProvider: "firstParty",
    email: "someone@example.com",
    // A plan that Goober has no name for.
    subscriptionType: plan ?? "something_new",
  });
}

export class ClaudeTool {
  readonly #goober: Goober;
  readonly #home: string;

  constructor(goober: Goober) {
    this.#goober = goober;
    this.#home = join(goober.dir, "claude-plan");
  }

  /** From now on the engine finds this. Whether a plan is used up isn't here. */
  async is(state: ClaudePlanState): Promise<void> {
    const { tool, version, oldest } = state;
    const at = (...parts: string[]) => join(this.#home, ...parts);
    const [folder, program] = [at("bin"), at("first/claude")];
    for (const each of [folder, at("first"), at("say")])
      await mkdir(each, { recursive: true, mode: 0o755 });
    await rm(join(folder, "claude"), { force: true });
    if (tool !== "missing") {
      const printed = tool === "silent" ? "" : `${version ?? oldest} (Name)\n`;
      await this.#put(at("say/version"), printed);
      await this.#put(at("say/status"), statusOf(state));
      await copyFile(SCRIPT, program);
      // Others on this Mac could change that one.
      await chmod(program, tool === "not_safe" ? 0o777 : 0o755);
      await symlink(program, join(folder, "claude"));
    }
    // Only an engine for tests has this one.
    const outcome = await this.#goober.call("fake.claude_plan" as Method, {
      folders: [folder],
      signed: tool === "not_original",
    });
    if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  }

  /** In one step, because it may be reading. */
  async #put(place: string, text: string): Promise<void> {
    await writeFile(`${place}.next`, text);
    await rename(`${place}.next`, place);
  }
}
