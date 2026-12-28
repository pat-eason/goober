import type { ReviewComment, ReviewPlace } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { type Engine, Pad } from "./pad.ts";

const FOLDER = "folder";
const at = (line: number, path = "a.ts"): ReviewPlace => ({
  path,
  side: "new",
  start_line: line,
  end_line: line,
});

/** Keeps comments as the engine does. */
class Fake implements Engine {
  readonly comments = new Map<string, ReviewComment>();
  readonly calls: string[] = [];
  splits = 0;
  /** What the next call is refused with. */
  refuses: string | undefined;
  /** The next call is done, and nobody hears of it. */
  isLost = false;
  #last = 0;

  async #answer(does: () => ReviewComment): Promise<ReviewComment> {
    await Promise.resolve();
    if (this.refuses) throw { code: this.refuses };
    const comment = does();
    this.comments.set(comment.id, comment);
    if (!this.isLost) return comment;
    this.isLost = false;
    throw { code: "connection_lost" };
  }

  add: Engine["add"] = ({ client_id, place, quote, body }) => {
    this.calls.push(`add ${body}`);
    return this.#answer(() => {
      const there = [...this.comments.values()].find(
        (it) => it.client_id === client_id,
      );
      const revision = ++this.#last;
      return (
        there ?? {
          id: `c${revision}`,
          client_id,
          state: "draft",
          place,
          quote: quote ?? null,
          body,
          lines: "current",
          send_id: null,
          revision,
          created_at: 0,
          changed_at: 0,
        }
      );
    });
  };

  update: Engine["update"] = ({ id, body, revision, writing }) => {
    this.calls.push(`${writing ? "still" : "done"} ${body}`);
    return this.#answer(() => {
      const now = this.comments.get(id);
      if (now === undefined) throw { code: "comment_not_found" };
      if (now.state !== "draft") throw { code: "comment_sent" };
      if (now.revision !== revision) throw { code: "comment_changed" };
      if (now.body === body) return now;
      return { ...now, body, revision: ++this.#last };
    });
  };

  async delete({ id }: ReviewComment) {
    this.calls.push(`delete ${id}`);
    if (!this.comments.delete(id)) throw { code: "comment_not_found" };
  }

  codeOf = (error: unknown) => (error as { code?: string }).code;
  split = () => {
    this.splits++;
  };

  bodies = () => [...this.comments.values()].map(({ body }) => body);
}

let engine: Fake;
let pad: Pad;
const open = () => {
  const it = pad.open();
  if (it === undefined) throw new Error("nothing is open");
  return it;
};
const write = (text: string) => pad.type(open().key, text);

beforeEach(() => {
  vi.useFakeTimers();
  engine = new Fake();
  let last = 0;
  pad = new Pad(engine, () => `key${++last}`);
});
afterEach(() => vi.useRealTimers());

test("a comment is stored while it is written, and once more at the end", async () => {
  pad.begin(FOLDER, at(3), "three");
  expect(open()).toMatchObject({ text: "", place: at(3), quote: "three" });
  write("W");
  write("Why");
  expect(engine.calls).toEqual([]);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(engine.calls).toEqual(["add Why"]);
  write("Why is");
  write("Why is this here?");
  await vi.advanceTimersByTimeAsync(1_000);
  expect(engine.calls).toEqual(["add Why", "still Why is this here?"]);
  expect(open().text).toBe("Why is this here?");

  // The end says that nothing has to stay of what it was before.
  await pad.close(open().key);
  expect(engine.calls.at(-1)).toBe("done Why is this here?");
  expect(engine.bodies()).toEqual(["Why is this here?"]);
  expect(pad.in(FOLDER)).toEqual([]);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(engine.calls).toHaveLength(3);
});

test("the next line keeps what was written about the one before", async () => {
  pad.begin(FOLDER, at(3), "three");
  write("First");
  pad.begin(FOLDER, at(9), "nine");
  expect(pad.in(FOLDER).filter((it) => it.isOpen)).toHaveLength(1);
  write("Second");
  expect(await pad.settled(FOLDER)).toBe(true);
  expect(engine.bodies()).toEqual(["First", "Second"]);
  expect(engine.calls).toEqual(["add First", "add Second"]);
});

test("nothing was written, so there is nothing", async () => {
  pad.begin(FOLDER, at(3), "three");
  write("  \n");
  await vi.advanceTimersByTimeAsync(5_000);
  await pad.close(open().key);
  expect(engine.calls).toEqual([]);
  expect(pad.in(FOLDER)).toEqual([]);
});

test("whoever comes back to the same lines goes on with that", async () => {
  pad.begin(FOLDER, at(3), "three");
  write("Half a ");
  const { key } = open();
  const closed = pad.close(key);
  pad.begin(FOLDER, at(3), "three");
  await closed;
  expect(open()).toMatchObject({ key, text: "Half a " });
  write("Half a thought");
  await pad.close(key);
  expect(engine.bodies()).toEqual(["Half a thought"]);
});

test("a field gets the keyboard each time that the user goes to it", () => {
  pad.begin(FOLDER, at(3), "three");
  const { key, times } = open();
  expect([pad.takesKeys(key), pad.takesKeys(key)]).toEqual([true, false]);
  pad.begin(FOLDER, at(3), "three");
  expect(open()).toMatchObject({ key, times: times + 1 });
  // They were faster than the page, and are somewhere else now.
  pad.begin(FOLDER, at(5), "five");
  expect(pad.takesKeys(key)).toBe(false);
  expect(pad.takesKeys(open().key)).toBe(true);
});

test("what the engine doesn't take stays, and goes there later", async () => {
  engine.refuses = "not_connected";
  pad.begin(FOLDER, at(3), "three");
  pad.takesKeys(open().key);
  write("Keep me");
  expect(await pad.settled(FOLDER)).toBe(false);
  expect(pad.takesKeys(open().key)).toBe(false);
  expect(open()).toMatchObject({
    text: "Keep me",
    problem: { code: "not_connected" },
  });
  engine.refuses = undefined;
  pad.keepAll();
  await vi.advanceTimersByTimeAsync(0);
  expect(engine.bodies()).toEqual(["Keep me"]);
  expect(open().problem).toBeUndefined();
});

test("an answer that got lost makes no second comment", async () => {
  engine.isLost = true;
  pad.begin(FOLDER, at(3), "three");
  write("Once");
  await pad.keep(open().key);
  expect(open().problem).toEqual({ code: "connection_lost" });
  write("Once only");
  await pad.close(open().key);
  expect(engine.bodies()).toEqual(["Once only"]);
});

test("another window has changed it, so nobody writes over that", async () => {
  pad.begin(FOLDER, at(3), "three");
  write("Mine");
  await pad.close(open().key);
  const [stored] = engine.comments.values();
  if (stored === undefined) throw new Error("nothing is stored");
  pad.edit(FOLDER, stored);
  write("Mine, and more");
  engine.comments.set(stored.id, { ...stored, body: "Theirs", revision: 99 });
  await pad.close(open().key);
  expect(engine.bodies()).toEqual(["Theirs", "Mine, and more"]);
  expect(engine.splits).toBe(1);
});

/** One that another window has sent while it is open in this one. */
async function sentElsewhere() {
  pad.begin(FOLDER, at(3), "three");
  write("Mine");
  await pad.keep(open().key);
  const [stored] = engine.comments.values();
  if (stored === undefined) throw new Error("nothing is stored");
  engine.comments.set(stored.id, { ...stored, state: "sent", revision: 99 });
}

test("what was sent stays as it is, and more about it is another comment", async () => {
  await sentElsewhere();
  write("Mine, and more");
  await pad.close(open().key);
  const states = [...engine.comments.values()].map((it) => it.state);
  expect(engine.bodies()).toEqual(["Mine", "Mine, and more"]);
  expect(states).toEqual(["sent", "draft"]);
  expect(engine.splits).toBe(1);
});

test("what was sent as it is on screen makes no second comment", async () => {
  await sentElsewhere();
  // Typed and taken back, so the engine is asked once more at the end.
  write("Mine!");
  write("Mine");
  await pad.close(open().key);
  expect(engine.bodies()).toEqual(["Mine"]);
  expect(engine.splits).toBe(0);
  expect(pad.in(FOLDER)).toEqual([]);
});

test("a comment without its text goes away", async () => {
  for (const ends of ["close", "remove"] as const) {
    pad.begin(FOLDER, at(3), "three");
    write("One");
    await pad.close(open().key);
    const [draft] = engine.comments.values();
    if (draft === undefined) throw new Error("nothing is stored");
    pad.edit(FOLDER, draft);
    // To take it away needs no other text.
    if (ends === "close") write("");
    await pad[ends](open().key);
    expect(engine.comments.size).toBe(0);
    expect(pad.in(FOLDER)).toEqual([]);
  }
});

test("nothing is kept of a folder that is gone for good", async () => {
  pad.begin("other", at(3), "three");
  write("Stays");
  await pad.keep(open().key);
  pad.begin(FOLDER, at(3), "three");
  write("Goes");
  pad.forget(FOLDER);
  expect(pad.in(FOLDER)).toEqual([]);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(engine.bodies()).toEqual(["Stays"]);
});

test("to look at a comment changes nothing", async () => {
  pad.begin(FOLDER, at(3), "three");
  write("One");
  await pad.close(open().key);
  const [stored] = engine.comments.values();
  if (stored === undefined) throw new Error("nothing is stored");
  engine.calls.length = 0;
  pad.edit(FOLDER, stored);
  await pad.keep(open().key);
  await pad.close(open().key);
  expect(engine.calls).toEqual([]);
});
