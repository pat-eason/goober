import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  BEHIND_MS,
  type Shelf,
  type Text,
  UnsentTexts,
} from "./unsent-texts.ts";

/** What the page has, for all windows, and gone when the app quits. */
class Memory implements Shelf {
  readonly all = new Map<string, string>();
  isFull = false;
  get length(): number {
    return this.all.size;
  }
  key = (at: number): string | null => [...this.all.keys()][at] ?? null;
  getItem = (name: string): string | null => this.all.get(name) ?? null;
  setItem = (name: string, text: string): void => {
    if (this.isFull) throw new Error("full");
    this.all.set(name, text);
  };
  removeItem = (name: string): void => {
    this.all.delete(name);
  };
}

class Engine {
  readonly has = new Map<string, string>();
  readonly told: string[] = [];
  isAway = false;
  refuses = "";
  /** Held back until somebody lets it go. */
  wait: Promise<void> | undefined;

  list = async (): Promise<Text[]> => {
    await this.wait;
    if (this.isAway) throw new Error("away");
    return [...this.has].map(([name, text]) => ({ name, text }));
  };
  keep = async (name: string, text: string | null): Promise<void> => {
    await this.wait;
    if (this.isAway) throw new Error("away");
    if (name === this.refuses) throw new Error("no");
    this.told.push(`${name}=${text}`);
    if (text === null) this.has.delete(name);
    else this.has.set(name, text);
  };
  isLost = (error: unknown): boolean => (error as Error).message === "away";
}

const app = (memory: Memory, engine: Engine) =>
  new UnsentTexts(() => memory, engine);

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

test("a text is there again after the app was closed", async () => {
  const engine = new Engine();
  const before = app(new Memory(), engine);
  before.setItem("draft/A", "Wat");
  before.setItem("draft/A", "Water");
  before.setItem("draft/B", "Sent since");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  before.removeItem("draft/B");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  // Not once for each key.
  expect(engine.told).toEqual([
    "draft/A=Water",
    "draft/B=Sent since",
    "draft/B=null",
  ]);

  const memory = new Memory();
  const after = app(memory, engine);
  expect(await after.bringBack()).toBe(true);
  expect(after.names("draft/")).toEqual(["draft/A"]);
  expect(after.getItem("draft/A")).toBe("Water");
  // What comes from the engine isn't told to it again.
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.told).toHaveLength(3);
});

test("only the first page of the app gets it", async () => {
  const engine = new Engine();
  engine.has.set("draft/A", "Old");
  const memory = new Memory();
  expect(await app(memory, engine).bringBack()).toBe(true);
  // It was sent from there, and the engine hasn't heard of that yet.
  memory.removeItem("draft/A");
  expect(await app(memory, engine).bringBack()).toBe(false);
  expect(memory.getItem("draft/A")).toBeNull();

  // Two that start at the same time: the first one to have the answer does it.
  const both = new Memory();
  const [one, other] = [app(both, engine), app(both, engine)];
  const done = await Promise.all([one.bringBack(), other.bringBack()]);
  expect(done).toEqual([true, false]);
});

test("what the page has already is newer", async () => {
  const engine = new Engine();
  engine.has.set("draft/A", "Old").set("draft/B", "Old");
  let go = () => {};
  engine.wait = new Promise((resolve) => {
    go = resolve;
  });
  const memory = new Memory();
  const page = app(memory, engine);
  const back = page.bringBack();
  page.setItem("draft/A", "New");
  page.setItem("draft/B", "New");
  page.removeItem("draft/B");
  go();
  expect(await back).toBe(false);
  expect(memory.getItem("draft/A")).toBe("New");
  expect(memory.getItem("draft/B")).toBeNull();
});

test("without the engine it waits, and nothing is lost", async () => {
  const engine = new Engine();
  engine.isAway = true;
  const page = app(new Memory(), engine);
  await expect(page.bringBack()).rejects.toThrow("away");
  page.setItem("draft/A", "One");
  page.setItem("draft/B", "Two");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  page.setItem("draft/A", "One and a half");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  engine.isAway = false;
  await page.tell();
  expect(engine.told.sort()).toEqual(["draft/A=One and a half", "draft/B=Two"]);

  // Any other refusal would be the same the next time. The others go on.
  engine.refuses = "draft/A";
  page.setItem("draft/A", "Refused");
  page.setItem("draft/B", "Three");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  await page.tell();
  expect(engine.told.slice(2)).toEqual(["draft/B=Three"]);
});

test("a text that changes while it is told is told again", async () => {
  const engine = new Engine();
  let go = () => {};
  engine.wait = new Promise((resolve) => {
    go = resolve;
  });
  const page = app(new Memory(), engine);
  page.setItem("draft/A", "One");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  page.setItem("draft/A", "Two");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.told).toEqual([]);
  go();
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.told).toEqual(["draft/A=One", "draft/A=Two"]);
});

test("when the page goes away, the engine is told at once", async () => {
  const engine = new Engine();
  const page = app(new Memory(), engine);
  page.setItem("draft/A", "Wat");
  page.tellAtOnce();
  await vi.advanceTimersByTimeAsync(0);
  expect(engine.told).toEqual(["draft/A=Wat"]);
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.told).toHaveLength(1);
});

test("taking away what is not there says nothing", async () => {
  const engine = new Engine();
  const page = app(new Memory(), engine);
  page.removeItem("begun/A");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.told).toEqual([]);
});

test("a full storage says so, and the engine is told what is left", async () => {
  const engine = new Engine();
  const memory = new Memory();
  const page = app(memory, engine);
  page.setItem("draft/A", "Old");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  memory.isFull = true;
  // As the outbox does it: what is there would be older than what is on the screen.
  expect(() => page.setItem("draft/A", "Much")).toThrow("full");
  page.removeItem("draft/A");
  await vi.advanceTimersByTimeAsync(BEHIND_MS);
  expect(engine.has.size).toBe(0);
});

/** Anything else that is put there would be gone when the app quits. */
test("nothing else in the page uses its storage", async () => {
  const top = join(import.meta.dirname, "../..");
  const using: string[] = [];
  for (const path of await readdir(top, { recursive: true })) {
    if (!/\.tsx?$/.test(path) || /\.test\.tsx?$/.test(path)) continue;
    const text = await readFile(join(top, path), "utf8");
    const code = text.replaceAll(/\/\*[\s\S]*?\*\/|\/\/.*/g, "");
    if (/\b(local|session)Storage\b/.test(code)) using.push(path);
  }
  expect(using).toEqual(["nav/data/unsent.ts"]);
});
