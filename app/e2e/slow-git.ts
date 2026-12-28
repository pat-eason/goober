// A repository whose files go through a filter that a test holds, so that a copy
// of it takes as long as the test wants, and doesn't work out when it says so.

import { existsSync } from "node:fs";
import { rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "@playwright/test";
import { git, type Workspace } from "./workspace.ts";

export class SlowGit {
  readonly #checkout: string;
  readonly #go: string;
  readonly #fails: string;
  readonly #begun: string;

  private constructor(ws: Workspace, checkout: string) {
    this.#checkout = checkout;
    this.#go = join(ws.folders, "go");
    this.#fails = join(ws.folders, "fails");
    this.#begun = join(ws.folders, "begun");
  }

  /** From now on every copy of this checkout waits. */
  static async hold(ws: Workspace, checkout: string): Promise<SlowGit> {
    const it = new SlowGit(ws, checkout);
    const smudge = [
      `touch '${it.#begun}'`,
      `while [ ! -e '${it.#go}' ]; do sleep 0.05; done`,
      `if [ -e '${it.#fails}' ]; then echo "$HOME/bin/odd is missing" >&2; exit 1; fi`,
      "cat",
    ].join("; ");
    await git(checkout, "config", "filter.odd.smudge", smudge);
    await git(checkout, "config", "filter.odd.required", "true");
    const rules = join(checkout, ".git/info/attributes");
    await writeFile(rules, "page.txt filter=odd\n");
    return it;
  }

  /** Git is in the middle of it. */
  async begun(): Promise<void> {
    await expect.poll(() => existsSync(this.#begun)).toBe(true);
  }

  /** It goes on, and this and every other copy works. */
  async works(): Promise<void> {
    await rm(this.#fails, { force: true });
    await writeFile(this.#go, "");
  }

  /** It goes on, and this and every other copy fails. */
  async fails(): Promise<void> {
    await writeFile(this.#fails, "");
    await writeFile(this.#go, "");
  }

  /** The next copy waits again. */
  async again(): Promise<void> {
    await rm(this.#go, { force: true });
    await rm(this.#begun, { force: true });
  }

  /** Every branch of the repository. */
  async branches(): Promise<string[]> {
    const all = await git(
      this.#checkout,
      ...["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    );
    return all.split("\n");
  }
}
