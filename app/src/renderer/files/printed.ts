// The file that a program in a terminal has printed the path of. Only one that is
// in a folder of the project, and is there: whatever else looks like a path stays
// text. A program can print anything, so this only opens it to look at, as a click
// in the drawer does, and what may contain secrets asks first.

import type { ProjectFolder } from "@goober/protocol";
import { foldersNow } from "../drawer/data/folders.ts";
import { hasCode } from "../nav/data/problems.ts";
import { call } from "../shell/engine.ts";

export interface FoundFile {
  folder: string;
  path: string;
}

/** The pointer goes over a line many times, and each asks. */
const KEEPS_MS = 5_000;
/** Each look at a folder starts git. The rest of a long line stays text. */
const MOST_AT_ONCE = 8;
let looking = 0;
const known = new Map<string, { at: number; names: Promise<Set<string>> }>();

/** The names of the files in one folder. None if there is no such folder. */
function filesIn(folder: string, inside: string): Promise<Set<string>> {
  const now = performance.now();
  for (const [key, { at }] of known) if (now - at > KEEPS_MS) known.delete(key);
  const key = `${folder} ${inside}`;
  const before = known.get(key)?.names;
  if (before) return before;
  if (looking >= MOST_AT_ONCE) return Promise.resolve(new Set());
  looking += 1;
  const names = call("files.list", {
    workspace_id: folder,
    folder: inside,
    show_ignored: true,
  })
    .then(
      ({ entries }) =>
        new Set(
          entries.flatMap(({ kind, name }) => (kind === "file" ? name : [])),
        ),
      (error) => {
        if (!hasCode(error, "file_not_found")) known.delete(key);
        return new Set<string>();
      },
    )
    .finally(() => {
      looking -= 1;
    });
  known.set(key, { at: now, names });
  return names;
}

/** `from` is where the program was started. */
export async function findPrinted(
  project: string,
  from: string,
  path: string,
): Promise<FoundFile | undefined> {
  const folders = await foldersNow(project);
  for (const it of placesOf(folders, from, path)) {
    const end = it.path.lastIndexOf("/");
    const names = await filesIn(it.folder, it.path.slice(0, Math.max(0, end)));
    if (names.has(it.path.slice(end + 1))) return it;
  }
  return undefined;
}

/** Where it can be, and what is most likely comes first. */
export function placesOf(
  folders: readonly ProjectFolder[],
  from: string,
  path: string,
): FoundFile[] {
  // Git writes `a/` and `b/` before the two sides of a change.
  const side = /^[ab]\/(?=.)/.exec(path)?.[0].length;
  const paths = side === undefined ? [path] : [path, path.slice(side)];
  const ready = folders.filter(({ state }) => state === "ready");
  return paths.flatMap((path) => {
    const whole = path.startsWith("/") ? path : `${from}/${path}`;
    const steps = stepsOf(whole);
    if (steps === undefined) return [];
    return ready
      .flatMap(({ id, path }) => {
        const top = path === "purged" ? undefined : stepsOf(path.text);
        const isInside = top?.every((it, at) => it === steps[at]);
        return top && isInside && steps.length > top.length
          ? { folder: id, path: steps.slice(top.length).join("/"), top }
          : [];
      })
      .sort((a, b) => b.top.length - a.top.length)
      .slice(0, 1)
      .map(({ folder, path }) => ({ folder, path }));
  });
}

/** Undefined when it leads out of the drive. */
function stepsOf(path: string): string[] | undefined {
  const steps: string[] = [];
  for (const step of path.split("/")) {
    if (step === "" || step === ".") continue;
    if (step !== "..") steps.push(step);
    else if (steps.pop() === undefined) return undefined;
  }
  return steps;
}
