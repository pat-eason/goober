// Where a text can be found that should be nowhere: in the page, in its memory, and
// in the files below a folder.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import type { Page } from "@playwright/test";

/**
 * Where a text can be found in the page: its markup, what its fields hold, and
 * everything that can be reached from the window and the elements, which
 * includes the state of every component.
 */
export const findInPage = (page: Page, text: string): Promise<string[]> =>
  page.evaluate((text) => {
    const found: string[] = [];
    if (document.documentElement.outerHTML.includes(text)) found.push("markup");
    const seen = new Set<object>();
    const open: [string, object][] = [["window", window]];
    for (const each of document.querySelectorAll("*")) open.push(["", each]);
    for (let next = open.pop(); next; next = open.pop()) {
      const [path, thing] = next;
      if (seen.has(thing)) continue;
      seen.add(thing);
      if (thing instanceof Map || thing instanceof Set)
        for (const each of thing.entries()) open.push([`${path}[]`, each]);
      for (const key of Reflect.ownKeys(thing)) {
        let value: unknown;
        try {
          value = Reflect.get(thing, key);
        } catch {
          continue;
        }
        const place = `${path}.${String(key)}`;
        if (typeof value === "string" && value.includes(text))
          found.push(place);
        if (
          value !== null &&
          (typeof value === "object" || typeof value === "function")
        )
          open.push([place, value]);
      }
      if (thing instanceof HTMLInputElement && thing.value.includes(text))
        found.push(`${path} value`);
    }
    return found;
  }, text);

/** Whether the memory of the page holds a text anywhere, garbage left out. */
export async function isInMemory(page: Page, text: string): Promise<boolean> {
  const tools = await page.context().newCDPSession(page);
  let snapshot = "";
  tools.on("HeapProfiler.addHeapSnapshotChunk", ({ chunk }) => {
    snapshot += chunk;
  });
  await tools.send("HeapProfiler.collectGarbage");
  await tools.send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
  await tools.detach();
  return snapshot.includes(text);
}

/** Files below a folder that have a text in them. */
export async function filesWith(
  folder: string,
  text: string,
): Promise<string[]> {
  const found: string[] = [];
  const all = await readdir(folder, { recursive: true, withFileTypes: true });
  for (const entry of all) {
    if (!entry.isFile()) continue;
    const path = join(entry.parentPath, entry.name);
    // It can be gone by now, as the log of the database can.
    const content = await readFile(path).catch(() => Buffer.alloc(0));
    if (
      content.includes(text) ||
      content.includes(Buffer.from(text, "utf16le"))
    )
      found.push(path);
  }
  return found;
}
