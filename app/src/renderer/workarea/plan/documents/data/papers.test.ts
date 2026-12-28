import type { DecisionWriter } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  type Copy,
  isUnsaved,
  type Keeper,
  PAUSE_MS,
  type Paper,
  Papers,
} from "./papers.ts";

const YOU: DecisionWriter = { kind: "user", agent_id: null, pairing_id: null };
const MARGO: DecisionWriter = { ...YOU, kind: "agent", agent_id: "margo" };

class Refused extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}

/** The engine as far as this is about it: all versions of one document. */
class Engine implements Keeper {
  readonly versions: Omit<Copy, "version">[] = [];
  /** What it says to everything as long as it is set. */
  refuses: string | undefined;
  /** Saves wait for this one. */
  gate: Promise<void> = Promise.resolve();

  get now(): Copy {
    const last = this.versions.at(-1);
    if (last === undefined) throw new Refused("document_not_found");
    return { ...last, version: this.versions.length };
  }
  add(change: Partial<Copy>, by = YOU): number {
    const { title, text } = this.versions.at(-1) ?? { title: "", text: "" };
    return this.versions.push({ title, text, ...change, by });
  }
  async #asked(base?: number) {
    await this.gate;
    if (this.refuses !== undefined) throw new Refused(this.refuses);
    if (base !== undefined && base !== this.versions.length)
      throw new Refused("document_changed");
  }

  async create(_plan: string, title: string, text: string) {
    await this.#asked();
    this.add({ title, text });
    return { id: "d", ...this.now };
  }
  async save(_id: string, base: number, text: string) {
    await this.#asked(base);
    return this.add({ text });
  }
  async rename(_id: string, title: string) {
    await this.#asked();
    return this.add({ title });
  }
  async restore(_id: string, version: number, base: number) {
    await this.#asked(base);
    const { title, text } = this.versions[version - 1] as Copy;
    return this.add({ title, text });
  }
  async read() {
    return this.versions.length === 0 ? undefined : this.now;
  }
  codeOf = (error: unknown) =>
    error instanceof Refused ? error.code : undefined;
}

class Shelf {
  readonly #all = new Map<string, string>();
  get length() {
    return this.#all.size;
  }
  key = (at: number) => [...this.#all.keys()][at] ?? null;
  getItem = (key: string) => this.#all.get(key) ?? null;
  setItem = (key: string, value: string) => void this.#all.set(key, value);
  removeItem = (key: string) => void this.#all.delete(key);
}

let engine: Engine;
let shelf: Shelf;
let papers: Papers;
let count: number;
const begin = () => {
  papers = new Papers(engine, shelf, () => `k${++count}`);
};
beforeEach(() => {
  vi.useFakeTimers();
  engine = new Engine();
  shelf = new Shelf();
  count = 0;
  begin();
});
afterEach(() => {
  vi.useRealTimers();
});

const pause = () => vi.advanceTimersByTimeAsync(PAUSE_MS);
const paper = (key: string): Paper => {
  const it = papers.get(key);
  if (it === undefined) throw new Error("nobody writes there");
  return it;
};
/** The user writes in a document that says "One." */
function editing(): string {
  engine.add({ title: "Plan", text: "One.\n" });
  return papers.begin("d", "s", engine.now).key;
}
const texts = () => engine.versions.map(({ text }) => text);

test("no version for a key, and one for a pause or for leaving", async () => {
  const key = editing();
  for (let at = 1; at <= 200; at += 1) {
    papers.type(key, { text: `One.\n${"x".repeat(at)}` });
    await vi.advanceTimersByTimeAsync(80);
  }
  expect(engine.versions).toHaveLength(1);
  await pause();
  expect(engine.versions).toHaveLength(2);
  await pause();
  // Nothing is different, so leaving adds none.
  expect(await papers.leave(key)).toBe(true);
  expect(engine.versions).toHaveLength(2);
  expect(papers.of("d")).toBeUndefined();
  expect(shelf.length).toBe(0);
});

test("a new one is with the engine once there is something in it", async () => {
  const { key } = papers.beginNew("s");
  expect(papers.beginNew("s").key).toBe(key);
  expect(await papers.leave(key)).toBe(true);
  expect(engine.versions).toEqual([]);

  const next = papers.beginNew("s").key;
  papers.type(next, { text: "Two." });
  await pause();
  expect(engine.versions).toEqual([{ title: "Plan", text: "Two.", by: YOU }]);
  expect(paper(next)).toMatchObject({ id: "d", isNew: true });
  papers.type(next, { title: "Payments", text: "Two and a half." });
  expect(await papers.leave(next)).toBe(true);
  expect(engine.now).toMatchObject({
    title: "Payments",
    text: "Two and a half.",
    version: 3,
  });
});

test("without a title it keeps the one it has", async () => {
  const key = editing();
  papers.type(key, { title: "  " });
  expect(isUnsaved(paper(key))).toBe(false);
  expect(await papers.leave(key)).toBe(true);
  expect(engine.versions).toHaveLength(1);
});

test("who has written nothing sees what somebody else writes", () => {
  const key = editing();
  engine.add({ text: "One. And two.\n" }, MARGO);
  papers.heard("d", engine.now);
  expect(paper(key)).toMatchObject({
    text: "One. And two.\n",
    renewed: MARGO,
    theirs: undefined,
  });
  papers.type(key, { text: "One. And two!\n" });
  expect(paper(key).renewed).toBeUndefined();
});

test("two texts stay two until the user says which one counts", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  // The engine is the one that says so, or an event is.
  expect(await papers.save(key)).toBe(false);
  const first = paper(key);
  expect(first).toMatchObject({ text: "Mine.\n", theirs: { version: 2 } });
  papers.heard("d", engine.now);
  expect(paper(key)).toEqual(first);
  // Nothing is sent again with a newer number by itself.
  papers.type(key, { text: "Mine!\n" });
  await pause();
  expect(await papers.leave(key)).toBe(false);
  expect(texts()).toEqual(["One.\n", "Theirs.\n"]);
  expect(paper(key).text).toBe("Mine!\n");
});

test("Keep mine: theirs is the version before it", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  await papers.save(key);
  expect(await papers.keepMine(key)).toBe(true);
  expect(texts()).toEqual(["One.\n", "Theirs.\n", "Mine.\n"]);
  expect(paper(key)).toMatchObject({ text: "Mine.\n", theirs: undefined });
});

test("Keep mine asks once more when a third one is faster", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  await papers.save(key);
  engine.add({ text: "Theirs again.\n" }, MARGO);
  expect(await papers.keepMine(key)).toBe(false);
  expect(paper(key)).toMatchObject({
    text: "Mine.\n",
    theirs: { version: 3, text: "Theirs again.\n" },
  });
});

test("when the page goes away before the user has said it, both are versions", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  await papers.save(key);
  // While it was open somewhere behind something else, they went on.
  engine.add({ text: "Theirs, and more.\n" }, MARGO);
  papers.heard("d", engine.now);
  papers.goAway();
  await vi.advanceTimersByTimeAsync(0);
  expect(texts()).toEqual([
    "One.\n",
    "Theirs.\n",
    "Theirs, and more.\n",
    "Mine.\n",
  ]);
  expect(shelf.length).toBe(0);
});

test("Take theirs: mine is a version as well, and there is a way back", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  await papers.save(key);
  const undo = await papers.takeTheirs(key);
  expect(texts()).toEqual(["One.\n", "Theirs.\n", "Mine.\n", "Theirs.\n"]);
  expect(paper(key)).toMatchObject({ text: "Theirs.\n", theirs: undefined });
  expect(isUnsaved(paper(key))).toBe(false);
  await undo?.();
  expect(engine.now.text).toBe("Mine.\n");
});

test("Take theirs keeps mine on the screen when it can't be saved", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ text: "Theirs.\n" }, MARGO);
  await papers.save(key);
  engine.refuses = "not_connected";
  expect(await papers.takeTheirs(key)).toBeUndefined();
  expect(paper(key)).toMatchObject({
    text: "Mine.\n",
    problem: "not_connected",
    theirs: { text: "Theirs.\n" },
  });
});

test("only another title takes nothing from the user's text", () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  engine.add({ title: "Payments" }, MARGO);
  papers.heard("d", engine.now);
  expect(paper(key)).toMatchObject({
    title: "Payments",
    text: "Mine.\n",
    theirs: undefined,
    base: { version: 2 },
  });
});

test("what is typed while it is being saved is saved after that", async () => {
  const key = editing();
  let open = () => {};
  engine.gate = new Promise((resolve) => {
    open = resolve;
  });
  papers.type(key, { text: "Mine.\n" });
  const leaving = papers.leave(key);
  await vi.advanceTimersByTimeAsync(0);
  papers.type(key, { text: "Mine, and more.\n" });
  open();
  expect(await leaving).toBe(true);
  expect(texts()).toEqual(["One.\n", "Mine.\n", "Mine, and more.\n"]);
});

test("the version that is being saved is not taken for somebody else's", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  let open = () => {};
  engine.gate = new Promise((resolve) => {
    open = resolve;
  });
  const saving = papers.save(key);
  await vi.advanceTimersByTimeAsync(0);
  papers.type(key, { text: "Mine, and more.\n" });
  // The event can be here before the answer is.
  papers.heard("d", { ...engine.now, version: 2, text: "Mine.\n" });
  open();
  await saving;
  expect(paper(key)).toMatchObject({
    text: "Mine, and more.\n",
    theirs: undefined,
    renewed: undefined,
  });
});

test("without a connection it stays, and is saved once there is one", async () => {
  const key = editing();
  engine.refuses = "not_connected";
  papers.type(key, { text: "Mine.\n" });
  expect(await papers.leave(key)).toBe(false);
  expect(paper(key).problem).toBe("not_connected");
  engine.refuses = undefined;
  papers.tryAgain();
  await vi.advanceTimersByTimeAsync(0);
  expect(engine.now.text).toBe("Mine.\n");
  expect(paper(key).problem).toBeUndefined();
});

test("a page that is loaded again has what was not saved", async () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  const { key: fresh } = papers.beginNew("s");
  papers.type(fresh, { text: "New." });
  begin();
  expect(papers.of("d")).toMatchObject({ key, text: "Mine.\n" });
  expect(papers.all().find(({ isNew }) => isNew)?.text).toBe("New.");
  expect(await papers.leave(key)).toBe(true);
  expect(engine.now.text).toBe("Mine.\n");
});

test("a new one is made once, whenever the page goes away", async () => {
  const { key } = papers.beginNew("s");
  papers.type(key, { text: "New." });
  papers.goAway();
  await vi.advanceTimersByTimeAsync(0);
  expect(texts()).toEqual([]);
  begin();
  papers.saveAll();
  await vi.advanceTimersByTimeAsync(0);
  expect(texts()).toEqual(["New."]);
  // The user goes on with that one.
  expect(papers.get(key)).toMatchObject({ id: "d", text: "New." });
});

test("who was writing as the page went away goes on, with what was saved by then", async () => {
  engine.add({ title: "Retries", text: "One." });
  const { key } = papers.begin("d", "s", engine.now);
  papers.type(key, { text: "One, and mine." });
  // The page is gone before the engine has answered.
  engine.add({ text: "One, and mine." });
  begin();
  papers.heard("d", engine.now);
  expect(papers.get(key)).toMatchObject({
    text: "One, and mine.",
    base: engine.now,
    theirs: undefined,
  });
  expect(shelf.length).toBe(0);
});

test("what was deleted for good is nowhere", () => {
  const key = editing();
  papers.type(key, { text: "Mine.\n" });
  papers.type(papers.beginNew("s").key, { text: "New." });
  papers.forget({ id: "d" });
  expect(papers.all()).toHaveLength(1);
  papers.forget({ plan: "s" });
  expect(papers.all()).toEqual([]);
  expect(shelf.length).toBe(0);
});
