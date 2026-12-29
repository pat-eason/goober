import type { Message } from "@goober/protocol";
import { beforeEach, expect, test } from "vitest";
import { Outbox, type Post, type Shelf } from "./outbox.ts";

class Shelves implements Shelf {
  readonly all = new Map<string, string>();
  room = Infinity;
  get length() {
    return this.all.size;
  }
  key = (at: number) => [...this.all.keys()][at] ?? null;
  getItem = (key: string) => this.all.get(key) ?? null;
  setItem = (key: string, text: string) => {
    if (text.length > this.room) throw new Error("full");
    this.all.set(key, text);
  };
  removeItem = (key: string) => {
    this.all.delete(key);
  };
}

const LINE = { session: "s" };
const THREAD = { session: "s", thread: "t" };

let shelf: Shelves;
let stored: Message[];
/** What happens to the next requests: each a word, and the default is "ok". */
let fate: (
  | "ok"
  | "refuse"
  | "lose"
  | "lose but store"
  // Stored with a time that the clock of this page does not go by.
  | "lose but store long ago"
  | "never"
)[];
/** What the engine stored for each `client_id`. */
let byClient: Map<string, Message>;
/** Every `client_id` that came, in order. */
let clients: string[];
/** The name of the skill that came with each of them. */
let skills: (string | undefined)[];
let pages: Set<string>;
let reachable: boolean;

const message = (text: string, created_at = Date.now()): Message =>
  ({
    id: `m${stored.length}`,
    author: "user",
    body: { text },
    created_at,
  }) as Message;

const post: Post = {
  async send(_line, text, client, skill) {
    clients.push(client);
    skills.push(skill?.name);
    const what = fate.shift() ?? "ok";
    if (what === "never") return new Promise(() => {});
    if (what === "refuse") throw { code: "nobody_to_answer" };
    if (what === "lose") throw { code: "connection_lost" };
    // As the engine does it: the same id is the same message.
    const known = byClient.get(client);
    if (known) return { seq: 1, value: known };
    const long = what === "lose but store long ago";
    stored.push(message(text, long ? Date.now() - 600_000 : Date.now()));
    byClient.set(client, stored.at(-1) as Message);
    if (what.startsWith("lose but store")) throw { code: "connection_lost" };
    return { seq: 1, value: stored.at(-1) as Message };
  },
  async recent() {
    if (!reachable) throw { code: "not_connected" };
    return stored;
  },
  codeOf: (error) => (error as { code?: string }).code,
  isThere: async (page) => pages.has(page),
  sent() {},
};

beforeEach(() => {
  shelf = new Shelves();
  stored = [];
  fate = [];
  byClient = new Map();
  clients = [];
  skills = [];
  pages = new Set(["one", "two"]);
  reachable = true;
});

const texts = () => stored.map(({ body }) => (body as { text: string }).text);
const states = (outbox: Outbox) =>
  outbox.unsent(LINE).map(({ text, state }) => `${text}: ${state}`);

test("a skill goes along each time, also from another window", async () => {
  const skill = {
    name: "plan",
    place: "claude_skills",
    folder_id: null,
  } as const;
  const one = new Outbox("one", shelf, post);
  fate = ["refuse"];
  await one.send(LINE, "/plan it", [], skill);
  const two = new Outbox("two", shelf, post);
  const [unsent] = two.unsent(LINE);
  expect(unsent).toMatchObject({ state: "failed", skill });
  await two.again(LINE, unsent?.key ?? "");
  // The same text without one is only a text.
  await two.send(LINE, "/plan it");
  expect(skills).toEqual(["plan", "plan", undefined]);
});

test("a draft is there for every window, and goes with its session", () => {
  const one = new Outbox("one", shelf, post);
  one.setDraft(LINE, "half a thou");
  one.setDraft(THREAD, "aside");
  one.setDraft({ session: "sess" }, "another session");
  const two = new Outbox("two", shelf, post);
  expect(two.draft(LINE)).toBe("half a thou");
  expect(two.draft(THREAD)).toBe("aside");
  two.setDraft(LINE, "half a thought");
  one.changed("goober.draft/s");
  expect(one.draft(LINE)).toBe("half a thought");
  one.addToDraft(LINE, "and more");
  expect(one.draft(LINE)).toBe("half a thought\n\nand more");
  // An empty field leaves nothing behind.
  one.setDraft(THREAD, "");
  expect([...shelf.all.keys()].sort()).toEqual([
    "goober.draft/s",
    "goober.draft/sess",
  ]);
  one.setDraft(THREAD, "aside");
  one.forget("s");
  expect([...shelf.all.keys()]).toEqual(["goober.draft/sess"]);
  expect(one.draft(LINE)).toBe("");
});

test("what the app has begun is nothing that the user has written", () => {
  const outbox = new Outbox("one", shelf, post);
  outbox.begin(THREAD, "@finch ");
  expect(outbox.draft(THREAD)).toBe("@finch ");
  expect(outbox.hasWritten(THREAD)).toBe(false);
  // Also in another window.
  expect(new Outbox("two", shelf, post).hasWritten(THREAD)).toBe(false);
  // What was taken back goes in its place, and not after it.
  outbox.addToDraft(THREAD, "@margo why?");
  expect(outbox.draft(THREAD)).toBe("@margo why?");
  expect(outbox.hasWritten(THREAD)).toBe(true);
  // It never takes the place of something that somebody has written.
  outbox.begin(THREAD, "@finch ");
  expect(outbox.draft(THREAD)).toBe("@margo why?");
  // Written by the user, the same is theirs.
  outbox.setDraft(THREAD, "@finch ");
  expect(outbox.hasWritten(THREAD)).toBe(true);
  outbox.setDraft(THREAD, "");
  outbox.begin(THREAD, "@finch ");
  outbox.forget("s");
  expect(shelf.all.size).toBe(0);
});

test("it begins the same way again for as long as the user leaves it there", () => {
  const outbox = new Outbox("one", shelf, post);
  outbox.begin(THREAD, "@finch ");
  outbox.setDraft(THREAD, "@finch why?");
  expect(outbox.hasWritten(THREAD)).toBe(true);
  outbox.beginAgain(THREAD);
  expect(outbox.draft(THREAD)).toBe("@finch ");
  expect(outbox.hasWritten(THREAD)).toBe(false);
  outbox.setDraft(THREAD, "why?");
  outbox.beginAgain(THREAD);
  expect(outbox.draft(THREAD)).toBe("");
  outbox.setDraft(THREAD, "@finch why?");
  outbox.beginAgain(THREAD);
  expect(outbox.draft(THREAD)).toBe("");
});

test("it knows in which sessions a text of the user's was left", async () => {
  const outbox = new Outbox("one", shelf, post);
  expect([...outbox.written()]).toEqual([]);
  outbox.setDraft({ session: "a" }, "Half");
  outbox.setDraft({ session: "b", thread: "t" }, "Half");
  outbox.setDraft({ session: "blank" }, "  \n");
  // The app has put that there, and nobody has gone on from it.
  outbox.begin({ session: "begun", thread: "t" }, "@finch ");
  expect([...outbox.written()]).toEqual(["a", "b"]);
  // The same thing while nothing changes, or it is drawn again and again.
  expect(outbox.written()).toBe(outbox.written());

  fate = ["refuse", "ok", "never"];
  await outbox.send({ session: "refused" }, "No");
  await outbox.send({ session: "sent" }, "Yes");
  void outbox.send({ session: "on its way" }, "Soon");
  outbox.setDraft({ session: "a" }, "");
  expect([...outbox.written()]).toEqual(["b", "refused"]);
  outbox.forget("b");
  expect([...outbox.written()]).toEqual(["refused"]);
  // Another window did it.
  shelf.all.clear();
  outbox.changed(null);
  expect([...outbox.written()]).toEqual([]);
});

test("a draft that does not fit is still there in this window", () => {
  const outbox = new Outbox("one", shelf, post);
  outbox.setDraft(LINE, "short");
  shelf.room = 10;
  outbox.setDraft(LINE, "a longer text than fits");
  expect(outbox.draft(LINE)).toBe("a longer text than fits");
  // Not an old one for the others.
  expect(shelf.all.size).toBe(0);
});

test("what is sent is here until the engine has it, and then nowhere", async () => {
  const outbox = new Outbox("one", shelf, post);
  const done = outbox.send(LINE, "hello");
  expect(states(outbox)).toEqual(["hello: sending"]);
  expect(shelf.all.size).toBe(1);
  await done;
  expect(states(outbox)).toEqual([]);
  expect(shelf.all.size).toBe(0);
  expect(texts()).toEqual(["hello"]);
});

test("messages arrive in the order in which they were sent", async () => {
  const outbox = new Outbox("one", shelf, post);
  const all = ["1", "2", "3"].map((text) => outbox.send(LINE, text));
  await Promise.all(all);
  expect(texts()).toEqual(["1", "2", "3"]);
});

test("one that is refused stays, with the reason, and can be sent again", async () => {
  const outbox = new Outbox("one", shelf, post);
  fate = ["refuse"];
  await outbox.send(LINE, "hello");
  const [unsent] = outbox.unsent(LINE);
  expect(unsent).toMatchObject({ state: "failed", code: "nobody_to_answer" });
  await outbox.again(LINE, unsent?.key as string);
  expect(texts()).toEqual(["hello"]);
  expect(outbox.unsent(LINE)).toEqual([]);
});

test("after a lost answer the engine is asked, and nothing is sent twice", async () => {
  const outbox = new Outbox("one", shelf, post);
  stored.push(message("yes"));
  fate = ["lose but store"];
  await outbox.send(LINE, "yes", stored);
  expect(states(outbox)).toEqual(["yes: unsure"]);
  // While nobody can be asked it stays like that.
  reachable = false;
  await outbox.look(LINE);
  expect(states(outbox)).toEqual(["yes: unsure"]);
  reachable = true;
  await outbox.look(LINE);
  expect(outbox.unsent(LINE)).toEqual([]);
  expect(texts()).toEqual(["yes", "yes"]);
});

test("a lost message is said to be lost, and never goes out by itself", async () => {
  const outbox = new Outbox("one", shelf, post);
  // The same words from before are not this message.
  stored.push(message("yes"));
  fate = ["lose"];
  await outbox.send(LINE, "yes", stored);
  await outbox.look(LINE);
  expect(outbox.unsent(LINE)).toMatchObject([
    { state: "failed", code: "connection_lost" },
  ]);
  expect(texts()).toEqual(["yes"]);
  await outbox.again(LINE, outbox.unsent(LINE)[0]?.key as string);
  expect(texts()).toEqual(["yes", "yes"]);
});

test("a message goes with its own key, and with the same one again", async () => {
  const outbox = new Outbox("one", shelf, post);
  // The engine has it, but its time is not one that the look believes.
  fate = ["lose but store long ago"];
  await outbox.send(LINE, "once");
  await outbox.look(LINE);
  const [unsent] = outbox.unsent(LINE);
  expect(unsent).toMatchObject({ state: "failed" });
  await outbox.again(LINE, unsent?.key as string);
  // Sent again with the same key, it is the message the engine had.
  expect(clients).toEqual([unsent?.key, unsent?.key]);
  expect(texts()).toEqual(["once"]);
  expect(outbox.unsent(LINE)).toEqual([]);
  // Another message has another key.
  await outbox.send(LINE, "once");
  expect(new Set(clients).size).toBe(2);
  expect(texts()).toEqual(["once", "once"]);
});

test("one that arrived after somebody looked is not sent again", async () => {
  const outbox = new Outbox("one", shelf, post);
  fate = ["lose"];
  await outbox.send(LINE, "late");
  await outbox.look(LINE);
  stored.push(message("late"));
  await outbox.again(LINE, outbox.unsent(LINE)[0]?.key as string);
  expect(texts()).toEqual(["late"]);
  expect(outbox.unsent(LINE)).toEqual([]);
});

test("the same words twice are two messages", async () => {
  const outbox = new Outbox("one", shelf, post);
  fate = ["lose but store", "lose"];
  await outbox.send(LINE, "go on");
  await outbox.send(LINE, "go on");
  await outbox.look(LINE);
  expect(states(outbox)).toEqual(["go on: failed"]);
  expect(texts()).toEqual(["go on"]);
});

test("a page that is gone leaves its message to the next one", async () => {
  fate = ["never"];
  const one = new Outbox("one", shelf, post);
  void one.send(LINE, "hello");
  await Promise.resolve();
  const two = new Outbox("two", shelf, post);
  // As long as the first one is there it knows best.
  await two.look(LINE);
  expect(states(two)).toEqual(["hello: sending"]);
  pages.delete("one");
  await two.look(LINE);
  expect(states(two)).toEqual(["hello: failed"]);
  await two.again(LINE, two.unsent(LINE)[0]?.key as string);
  expect(texts()).toEqual(["hello"]);
  expect(shelf.all.size).toBe(0);
});

test("what cannot be read is nothing", () => {
  shelf.setItem("goober.outbox/s", "{not json");
  expect(new Outbox("one", shelf, post).unsent(LINE)).toEqual([]);
});
