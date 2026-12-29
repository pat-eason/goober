import { expect, test, vi } from "vitest";
import { type Brief, Briefs, doneWriting, isWritten } from "./briefs.ts";
import { Shelves } from "./for-tests.ts";

const said = (text: string, message = "m"): Brief => ({
  text,
  from: { message, agent: "a" },
  isChanged: false,
});

test("what somebody wrote is there after the page was loaded again", () => {
  const shelf = new Shelves();
  const before = new Briefs(shelf);
  before.change("one", { writing: "Half a sent" });
  before.change("two", { brief: said("Build it."), tool: "codex" });

  const after = new Briefs(shelf);
  expect(after.of("one")).toEqual({ writing: "Half a sent" });
  expect(after.of("two")).toEqual({ brief: said("Build it."), tool: "codex" });
  expect(after.of("three")).toEqual({});
});

test("a change of one thing leaves the rest, and tells who watches", () => {
  const briefs = new Briefs(new Shelves());
  const told = vi.fn();
  const stop = briefs.watch(told);
  briefs.change("s", { brief: said("Build it.") });
  briefs.change("s", { tool: "codex" });
  expect(briefs.of("s")).toEqual({ brief: said("Build it."), tool: "codex" });
  // The same object until something changes, or a screen would draw forever.
  expect(briefs.of("s")).toBe(briefs.of("s"));
  expect(told).toHaveBeenCalledTimes(2);
  stop();
  briefs.forget("s");
  expect(told).toHaveBeenCalledTimes(2);
});

test("two windows have the same text", () => {
  const shelf = new Shelves();
  const [one, two] = [new Briefs(shelf), new Briefs(shelf)];
  one.change("s", { writing: "From here" });
  two.changed("goober.brief/s");
  expect(two.of("s")).toEqual({ writing: "From here" });

  one.forget("s");
  two.changed("goober.brief/s");
  expect(two.of("s")).toEqual({});
  // The drafts of the chat are on the same shelf.
  const told = vi.fn();
  two.watch(told);
  two.changed("goober.draft/s");
  expect(told).not.toHaveBeenCalled();
  two.changed(null);
  expect(told).toHaveBeenCalledOnce();
});

test("a message that was deleted for good takes its copies along", () => {
  const shelf = new Shelves();
  const briefs = new Briefs(shelf);
  briefs.change("one", { brief: said("secret", "gone") });
  briefs.change("two", {
    brief: { text: "My own", isChanged: true },
    offered: said("secret", "gone"),
  });
  briefs.change("three", { brief: said("other", "stays") });
  briefs.forgetMessage("gone");
  expect(briefs.of("one")).toEqual({});
  expect(briefs.of("two").brief?.text).toBe("My own");
  expect(briefs.of("three").brief?.text).toBe("other");
  expect([...shelf.all.values()].join()).not.toContain("secret");
});

test("a plan document is kept by its id, and what was there before comes back", () => {
  const shelf = new Shelves();
  const briefs = new Briefs(shelf);
  const brief = { text: "My own", isChanged: true };
  briefs.change("one", { brief });
  briefs.change("one", { document: "d1" });
  briefs.change("two", { document: "d2" });
  // After the page was loaded again as well.
  expect(new Briefs(shelf).of("one")).toEqual({ brief, document: "d1" });
  // It is no text of theirs, and they would lose nothing with it.
  expect(isWritten(briefs.of("two"))).toBe(false);
  briefs.forgetDocument("d1");
  expect(briefs.of("one")).toEqual({ brief });
  expect(briefs.of("two")).toEqual({ document: "d2" });
});

test("what was sent and waits is here until the tool has it", () => {
  const shelf = new Shelves();
  const briefs = new Briefs(shelf);
  briefs.change("one", { brief: said("Build it."), waits: "s1" });
  briefs.change("two", { brief: said("Build it."), waits: "s2" });
  briefs.change("three", { brief: said("Not sent.") });
  // After a restart it can have come back.
  expect(new Briefs(shelf).waiting()).toEqual([
    ["one", "s1"],
    ["two", "s2"],
  ]);
  briefs.hasGone("one");
  expect(briefs.of("one")).toEqual({});
  // The user came with another message meanwhile. That one is for the next tool.
  briefs.change("two", { offered: said("And this.") });
  briefs.hasGone("two");
  expect(briefs.of("two")).toEqual({ brief: said("And this.") });
  expect(briefs.waiting()).toEqual([]);
});

test("only what the user has typed is something to lose", () => {
  expect(isWritten({})).toBe(false);
  expect(isWritten({ brief: said("Build it.") })).toBe(false);
  // They have pressed Edit and typed nothing.
  expect(isWritten({ brief: said("Build it."), writing: "Build it." })).toBe(
    false,
  );
  expect(isWritten({ writing: "" })).toBe(false);
  expect(isWritten({ brief: said("Build it."), writing: "Build" })).toBe(true);
  expect(isWritten({ writing: "x" })).toBe(true);
  expect(isWritten({ brief: { text: "Mine", isChanged: true } })).toBe(true);
});

test("done with the field: what is there then", () => {
  const brief = said("Build it.");
  expect(doneWriting({ brief })).toEqual({ writing: undefined });
  expect(doneWriting({ brief, writing: "Build it." })).toEqual({
    writing: undefined,
  });
  // Where it came from stays with it.
  expect(doneWriting({ brief, writing: "Build it now." })).toMatchObject({
    brief: { ...brief, text: "Build it now.", isChanged: true },
    isEmpty: undefined,
  });
  expect(doneWriting({ brief, writing: " \n" })).toEqual({
    brief: undefined,
    writing: undefined,
    isEmpty: true,
  });
});
