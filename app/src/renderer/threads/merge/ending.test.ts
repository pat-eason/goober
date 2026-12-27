import type {
  ConfirmHow,
  Event,
  MergeDraft,
  Merged,
  MergePreview,
  Thread,
} from "@goober/protocol";
import { beforeEach, expect, test } from "vitest";
import { Ending, type Kept, type Source } from "./ending.ts";

const thread = (id: string) => ({ id }) as Thread;

/** An engine that answers as it is told, and remembers what it was asked. */
class Engine implements Source {
  seq = 10;
  now: MergePreview = {
    thread: thread("t"),
    into: null,
    rerouted: false,
    open_children: [],
    messages: 2,
    tokens: 100,
    waiting: 0,
    busy: null,
    draft: {
      agent_id: "a",
      recap_micro_usd: 500,
      handoff_micro_usd: 900,
      on_plan: false,
    },
  };
  refuses: string | undefined;
  written: Partial<MergeDraft> = {};
  readonly asked: unknown[] = [];

  async preview() {
    return { seq: this.seq, value: structuredClone(this.now) };
  }
  async draft(kind: string, shown: number | null, onPlan: boolean) {
    this.asked.push([kind, onPlan ? "plan" : shown]);
    this.#refuse();
    const draft_id = `d${this.seq}`;
    const base = { draft_id, agent_id: "a", complete: true, problem: null };
    return {
      seq: this.seq,
      value: { ...base, text: "By an agent", ...this.written },
    };
  }
  async confirm(seq: number, how: ConfirmHow) {
    this.asked.push([seq, how]);
    this.#refuse();
    return { seq: this.seq, value: {} as Merged };
  }
  codeOf = (error: unknown) => (error as Error).message;

  #refuse() {
    const code = this.refuses;
    this.refuses = undefined;
    if (code) throw new Error(code);
  }

  event(entity_type: string, kind: string, data = {}, id = "x"): Event {
    this.seq++;
    const base = { ts: 0, actor: "user", entity_type, entity_id: id, kind };
    return { seq: this.seq, ...base, data };
  }
}

let engine: Engine;
let kept: Kept | undefined;
let ending: Ending;
beforeEach(async () => {
  engine = new Engine();
  kept = undefined;
  ending = new Ending("t", engine, undefined, (now) => {
    kept = now;
  });
  await ending.look();
});

test("it ends as it was shown, with what the user wrote", async () => {
  ending.write("recap", "Mine");
  expect(await ending.confirm()).toBeDefined();
  ending.choose("full");
  await ending.confirm();
  ending.choose("handoff");
  ending.write("handoff", "A note");
  ending.call("  ");
  await ending.confirm();
  ending.call("Next");
  await ending.confirm();
  const note = { mode: "handoff", text: "A note", draft_id: null };
  expect(engine.asked).toEqual([
    [10, { mode: "recap", into_thread_id: null, text: "Mine", draft_id: null }],
    [10, { mode: "full", into_thread_id: null }],
    [10, { ...note, title: null }],
    [10, { ...note, title: "Next" }],
  ]);
  expect(kept).toEqual({
    mode: "handoff",
    recap: { text: "Mine" },
    handoff: { text: "A note" },
    title: "Next",
  });
});

test("a draft costs what was shown, and what was there can be had back", async () => {
  ending.write("recap", "Mine");
  await ending.draft("recap");
  expect(engine.asked).toEqual([["recap", 500]]);
  expect(ending.state().recap).toMatchObject({
    text: "By an agent",
    draft: { id: "d10", agent: "a", isWhole: true },
    before: "Mine",
  });
  // A second one does not take the place of what the user wrote.
  await ending.draft("recap");
  expect(ending.state().recap.before).toBe("Mine");
  ending.write("recap", "By an agent, and me");
  await ending.confirm();
  expect(engine.asked.at(-1)).toEqual([
    10,
    {
      mode: "recap",
      into_thread_id: null,
      text: "By an agent, and me",
      draft_id: "d10",
    },
  ]);
  ending.restore("recap");
  expect(ending.state().recap).toEqual({ text: "" });
  // Nothing is left of it, so it is nobody's draft any more.
  await ending.draft("recap");
  ending.write("recap", " ");
  ending.write("recap", "Mine again");
  expect(ending.state().recap).toEqual({ text: "Mine again" });
});

test("a dearer draft is not sent, and the new price is shown first", async () => {
  engine.refuses = "price_changed";
  engine.now.draft = {
    agent_id: "a",
    recap_micro_usd: 800,
    handoff_micro_usd: 1,
    on_plan: false,
  };
  await ending.draft("recap");
  expect(ending.state()).toMatchObject({ isDearer: true, recap: { text: "" } });
  expect(ending.state().drafting).toBeUndefined();
  await ending.draft("recap");
  expect(engine.asked).toEqual([
    ["recap", 500],
    ["recap", 800],
  ]);
  expect(ending.state().isDearer).toBe(false);
});

test("a draft that a plan pays for is asked for as that", async () => {
  engine.now.draft = {
    agent_id: "a",
    recap_micro_usd: null,
    handoff_micro_usd: null,
    on_plan: true,
  };
  await ending.look();
  await ending.draft("recap");
  expect(engine.asked).toEqual([["recap", "plan"]]);
});

test("a draft that gave nothing takes nothing away", async () => {
  ending.write("recap", "Mine");
  engine.written = { text: "", complete: false };
  await ending.draft("recap");
  expect(ending.state().recap).toEqual({ text: "Mine" });
  engine.refuses = "daily_stop";
  await ending.draft("recap");
  expect(ending.state().recap).toEqual({ text: "Mine" });
  expect(ending.state().error).toEqual(new Error("daily_stop"));
});

test("after a change nothing is confirmed before another look", async () => {
  await ending.draft("recap");
  engine.now.messages = 4;
  ending.receive(
    engine.event("message", "message.completed", { thread_id: "t" }),
  );
  expect(ending.state()).toMatchObject({
    isOutdated: true,
    recap: { text: "By an agent", draft: { isOld: true } },
  });
  expect(await ending.confirm()).toBeUndefined();
  expect(engine.asked).toHaveLength(1);
  await ending.look();
  expect(ending.state()).toMatchObject({
    isOutdated: false,
    last: { preview: { messages: 2 } },
    look: { seq: 11, preview: { messages: 4 } },
  });
  // The user has read it again, so it is theirs.
  ending.adopt("recap");
  await ending.confirm();
  expect(engine.asked.at(-1)).toMatchObject([11, { draft_id: null }]);
});

test("what the engine refuses leads to a new look, and no text is lost", async () => {
  await ending.draft("recap");
  ending.write("recap", "Edited");
  for (const [code, isOld] of [
    ["merge_target_changed", undefined],
    ["merge_target_busy", undefined],
    ["merge_stale", true],
  ] as const) {
    engine.refuses = code;
    engine.seq++;
    engine.now.into = thread(code);
    expect(await ending.confirm()).toBeUndefined();
    expect(ending.state()).toMatchObject({
      isOutdated: false,
      isEnding: false,
      look: { seq: engine.seq, preview: { into: { id: code } } },
      last: { seq: engine.seq - 1 },
      recap: { text: "Edited" },
    });
    expect(ending.state().recap.draft?.isOld).toBe(isOld);
  }
  // Anything else is said, and nothing is different.
  engine.refuses = "text_too_long";
  expect(await ending.confirm()).toBeUndefined();
  expect(ending.state().error).toEqual(new Error("text_too_long"));
  expect(ending.state().recap.text).toBe("Edited");
});

test("only what concerns it makes it look again", async () => {
  engine.now.into = thread("up");
  await ending.look();
  const other = [
    ["message", "message.completed", { thread_id: "elsewhere" }],
    ["message", "message.part_saved", { thread_id: "t" }],
    ["burst", "burst.started", { thread_id: "up" }],
    ["thread", "thread.forked", { parent_thread_id: "up" }],
    ["thread", "thread.renamed", {}],
    ["usage_event", "call.started", { thread_id: "t" }],
  ] as const;
  for (const [type, kind, data] of other)
    ending.receive(engine.event(type, kind, data));
  expect(ending.state().isOutdated).toBe(false);
  for (const [type, kind, data] of [
    ["message", "message.purged", { thread_id: "t" }],
    ["burst", "burst.started", { thread_id: "t" }],
    ["thread", "thread.forked", { parent_thread_id: "t" }],
    ["thread", "thread.merged", {}],
    ["thread", "thread.discarded", {}],
  ] as const) {
    ending.receive(engine.event(type, kind, data));
    expect(ending.state().isOutdated, kind).toBe(true);
    await ending.look();
  }
  // What was known before is no news.
  const old = { ...engine.event("thread", "thread.merged"), seq: 1 };
  ending.receive(old);
  expect(ending.state().isOutdated).toBe(false);
});

test("while somebody writes it waits, and looks by itself when that is over", async () => {
  engine.now.busy = "merge_target_busy";
  await ending.look();
  ending.write("recap", "Mine");
  expect(await ending.confirm()).toBeUndefined();
  expect(engine.asked).toEqual([]);
  engine.now.busy = null;
  ending.receive(engine.event("burst", "burst.finished", { thread_id: null }));
  await new Promise((resolve) => setTimeout(resolve));
  expect(ending.state()).toMatchObject({
    isOutdated: false,
    look: { preview: { busy: null } },
  });
  expect(await ending.confirm()).toBeDefined();
});
