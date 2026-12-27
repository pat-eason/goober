// For working on Goober: started from the repository, with an engine and a data
// directory that somebody names.

import { userInfo } from "node:os";
import { resolveDataDir } from "../data-dir.ts";
import { engineEnvironment, namedEngine } from "../engine/start.ts";
import type { Variant } from "./variant.ts";

/** It can stay out of the way of whoever is at the keyboard. */
export function wishedAppearance(env: NodeJS.ProcessEnv) {
  const wish = env.GOOBER_WINDOW;
  return wish === "hidden" || wish === "inactive" ? wish : "shown";
}

/**
 * A test does not write on the screen of whoever runs it. The one that looks at
 * notifications has replaced what shows them.
 */
export const wishesNotices = (env: NodeJS.ProcessEnv): boolean =>
  wishedAppearance(env) === "shown" || env.GOOBER_NOTIFICATIONS === "replaced";

/** A temporary directory, and nothing in anybody's Library. */
export const throwawayDataDir = (env: NodeJS.ProcessEnv): string =>
  resolveDataDir({
    env,
    homes: [env.HOME, userInfo().homedir].filter((home) => home !== undefined),
  });

export const variant: Variant = {
  devTools: true,
  // Whoever started it sees the log.
  explain: () => {},
  appearance: () => wishedAppearance(process.env),
  notifies: () => wishesNotices(process.env),
  engine: () => namedEngine(process.env),
  dataDir: () => throwawayDataDir(process.env),
  environment: (dataDir) => ({
    ...engineEnvironment(process.env),
    GOOBER_DATA_DIR: dataDir,
  }),
  engineBuild: undefined,
  mayRestart: async () => false,
};
