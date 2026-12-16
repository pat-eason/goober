// Which data directory this app and its engine work in. The rules are those of
// the crate goober-paths, which is the only place that names the real one.

import { realpathSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";

export const ENV_DATA_DIR = "GOOBER_DATA_DIR";

/**
 * A development build has to be told where to work, and refuses everything in
 * the user's Library. The live directory is in there, so this is stricter than
 * the engine and needs no second copy of the real path.
 *
 * A packaged app takes the variable too. Without it, it asks its engine.
 */
export function resolveDataDir(from: {
  env: NodeJS.ProcessEnv;
  packaged: boolean;
  homes: readonly string[];
  askEngine: () => string;
}): string {
  const chosen = from.env[ENV_DATA_DIR];
  if (!chosen && !from.packaged)
    throw new Error(
      `data_dir_required: set ${ENV_DATA_DIR} to a temporary directory`,
    );
  const dir = chosen || from.askEngine();
  if (!isAbsolute(dir))
    throw new Error(
      `data_dir_not_absolute: ${ENV_DATA_DIR} must be an absolute path`,
    );
  if (from.packaged) return dir;
  if (from.homes.length === 0) throw new Error("home_unset: there is no home");
  for (const home of from.homes)
    if (isInside(dir, join(home, "Library")))
      throw new Error(
        `data_dir_is_live: ${ENV_DATA_DIR} must not be in your Library`,
      );
  return resolve(dir);
}

/** As written and as it is on the drive, ignoring case as macOS does. */
function isInside(dir: string, around: string): boolean {
  const inside = (a: string, b: string) => {
    const way = relative(b.toLowerCase(), a.toLowerCase());
    return way === "" || (way !== ".." && !way.startsWith("../"));
  };
  return inside(dir, around) || inside(onDrive(dir), onDrive(around));
}

/** Without links, also when the last parts do not exist yet. */
function onDrive(path: string): string {
  const whole = resolve(path);
  try {
    return realpathSync.native(whole);
  } catch {
    const parent = dirname(whole);
    if (parent === whole) return whole;
    return join(onDrive(parent), whole.slice(parent.length));
  }
}
