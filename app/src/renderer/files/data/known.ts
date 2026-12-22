// Which file an id stands for. A layout has only ids in it, and the engine says
// beside it which path each of them is. All of that stays in memory here.
//
// A path goes back to the engine only as what to look at, and the engine checks
// it each time, wherever it came from.

import type { LayoutFile } from "@goober/protocol";

const files = new Map<string, LayoutFile>();
const listeners = new Set<() => void>();

export const watchFiles = (changed: () => void): (() => void) => {
  listeners.add(changed);
  return () => listeners.delete(changed);
};

/** As it is on the drive. Undefined once its name was deleted for good. */
export const pathOf = (file: LayoutFile | undefined): string | undefined =>
  file === undefined || file.path === "purged" ? undefined : file.path.text;

export function learn(all: readonly LayoutFile[]): void {
  let isNew = false;
  for (const file of all) {
    const known = files.get(file.ref);
    if (known && pathOf(known) === pathOf(file)) continue;
    files.set(file.ref, file);
    isNew = true;
  }
  if (isNew) for (const listener of [...listeners]) listener();
}

export const fileBy = (ref: string | null | undefined) => files.get(ref ?? "");
