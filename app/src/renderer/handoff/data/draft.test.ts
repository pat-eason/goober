import type {
  DraftHandoff,
  HandoffDrafted,
  HandoffDraftOffer,
  HandoffDraftPrice,
  HandoffDraftRunning,
  PriceHandoffDraft,
} from "@goober/protocol";
import { beforeEach, expect, test, vi } from "vitest";
import { type Brief, Briefs, isWritten } from "./briefs.ts";
import { Draft, type DraftEngine, type Told } from "./draft.ts";
import { Shelves } from "./for-tests.ts";

const SAID: Brief = {
  text: "Build it.",
  from: { message: "m", agent: "margo" },
  isChanged: false,
};
const OWN: Brief = { text: "My own words.", isChanged: true };

const offerOf = (
  agent_id: string,
  change: Partial<HandoffDraftOffer> = {},
): HandoffDraftOffer => ({
  agent_id,
  provider: "anthropic",
  model: "large",
  micro_usd: 20_000,
  on_plan: false,
  credits: "no",
  messages: 4,
  left_out: 0,
  ...change,
});

const running = (agent_id = "margo", id = "d1"): HandoffDraftRunning => ({
  id,
  agent_id,
  provider: "anthropic",
  shown_micro_usd: 20_000,
  on_plan: false,
  on_credits: false,
});

const NO_MARKS = { read_files: false, read_web: false, outside: false };
const writes = (text: string): HandoffDrafted => ({
  outcome: "draft",
  agent_id: "margo",
  text,
  taken_off: null,
  messages: 4,
  made_from: ["first", "in a thread"],
  left_out: 0,
  marks: NO_MARKS,
  cost: { micro_usd: 9_000, basis: "measured" } as never,
});
const stopped: HandoffDrafted = {
  outcome: "unfinished",
  agent_id: "margo",
  why: "stopped",
  problem: null,
  cost: null,
};

/** An engine that answers when the test says so. */
class Engine implements DraftEngine {
  prices: Record<string, HandoffDraftOffer> = { margo: offerOf("margo") };
  running: HandoffDraftRunning | null = null;
  /** No price is told while it is off. */
  isThereAtAll = true;
  readonly asked: PriceHandoffDraft[] = [];
  readonly yes: DraftHandoff[] = [];
  readonly stopped: string[] = [];
  readonly told: Told[] = [];
  seen = true;
  fixed = false;
  page = "here";
  pages = ["here"];
  answer: (value: HandoffDrafted) => void = () => {};
  fail: (code: string) => void = () => {};

  async price(at: PriceHandoffDraft): Promise<{ value: HandoffDraftPrice }> {
    if (!this.isThereAtAll) throw { code: "not_connected" };
    this.asked.push(at);
    const all = Object.values(this.prices);
    const offer = this.prices[at.agent_id ?? ""] ?? all[0] ?? null;
    return { value: { offer, running: this.running } };
  }
  draft(yes: DraftHandoff): Promise<{ value: HandoffDrafted }> {
    this.yes.push(yes);
    return new Promise((resolve, reject) => {
      this.answer = (value) => resolve({ value });
      this.fail = (code) => reject({ code });
    });
  }
  async stop(id: string): Promise<void> {
    this.stopped.push(id);
  }
  codeOf = (error: unknown) => (error as { code: string }).code;
  isThere = async (page: string) => this.pages.includes(page);
  isSeen = () => this.seen;
  isFixed = () => this.fixed;
  tell = (told: Told) => void this.told.push(told);
}

let shelf: Shelves;
let briefs: Briefs;
let engine: Engine;
let draft: Draft;

/** All that has been answered is on the page. */
const settled = () => new Promise((resolve) => setTimeout(resolve));
const kept = () => briefs.of("s");
const texts = () => kept().draft?.others?.map(({ brief }) => brief?.text);

beforeEach(async () => {
  shelf = new Shelves();
  briefs = new Briefs(shelf);
  briefs.change("s", { brief: SAID });
  engine = new Engine();
  draft = new Draft("s", engine, briefs);
});

/** Somebody looks at the page, and has clicked. */
async function begun(offer = offerOf("margo")): Promise<void> {
  draft.want({ thread: undefined, agents: ["margo"] });
  await settled();
  void draft.write(offer);
}

const hears = (it: HandoffDraftRunning | null, thread: string | null = null) =>
  draft.heard({ session_id: "s", thread_id: thread, running: it });

test("only those who can write have an offer, the engine's choice first", async () => {
  engine.prices = { finch: offerOf("finch"), margo: offerOf("margo") };
  draft.want({ thread: "t", agents: ["margo", "finch", "ines"] });
  await settled();
  const agents = draft.state().offers?.map(({ agent_id }) => agent_id);
  // Ines is answered for with somebody else.
  expect(agents).toEqual(["finch", "margo"]);
  expect(engine.asked.every(({ thread_id }) => thread_id === "t")).toBe(true);
  expect(engine.yes).toEqual([]);

  // Nothing was said, or nobody can.
  engine.prices = {};
  await draft.look();
  expect(draft.state().offers).toEqual([]);
});

test("the click says back what was shown, all of it", async () => {
  const said = {
    session_id: "s",
    agent_id: "margo",
    shown_provider: "anthropic",
    shown_model: "large",
    shown_micro_usd: 20_000,
    shown_on_plan: false,
    shown_credits: "no",
  };
  await begun();
  expect(engine.yes).toEqual([said]);
  // One click after the other is one.
  void draft.write(offerOf("margo"));
  expect(engine.yes).toHaveLength(1);
  engine.answer(stopped);
  await settled();

  const onCredits = { provider: "claude_plan", model: "best", micro_usd: null };
  await begun(
    offerOf("margo", { ...onCredits, on_plan: true, credits: "allowed" }),
  );
  expect(engine.yes[1]).toEqual({
    ...said,
    shown_provider: "claude_plan",
    shown_model: "best",
    shown_micro_usd: null,
    shown_on_plan: true,
    shown_credits: "allowed",
  });
});

test("it is the text then, and the one from before is a click away", async () => {
  await begun();
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept().brief).toMatchObject({
    text: "From all of it.",
    isChanged: false,
    from: { agent: "margo", draft: { messages: 4, marks: NO_MARKS } },
  });
  expect(kept().draft?.asked).toBeUndefined();
  expect(texts()).toEqual(["Build it."]);
  // It was paid for, so nothing that comes by itself takes its place.
  expect(isWritten(kept())).toBe(true);

  const [before] = kept().draft?.others ?? [];
  draft.use(before ?? {});
  expect(kept().brief).toEqual(SAID);
  expect(texts()).toEqual(["From all of it."]);
  // And it is all there after the page was loaded again.
  expect(new Briefs(shelf).of("s")).toEqual(kept());
});

test("never over something that was typed since", async () => {
  await begun();
  briefs.change("s", { writing: "Build it. And" });
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept()).toMatchObject({ brief: SAID, writing: "Build it. And" });
  expect(kept().draft?.isLate).toBe(true);

  // What is in the field counts as well when the other one is wanted.
  const [late] = kept().draft?.others ?? [];
  draft.use(late ?? {});
  expect(kept().brief?.text).toBe("From all of it.");
  expect(kept().writing).toBeUndefined();
  expect(texts()).toEqual(["Build it. And"]);
  expect(kept().draft?.isLate).toBeUndefined();
});

test("never over a text that somebody has chosen since, or that is starting", async () => {
  await begun();
  briefs.change("s", { brief: OWN });
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept().brief).toEqual(OWN);
  expect(kept().draft?.isLate).toBe(true);

  await begun();
  engine.fixed = true;
  engine.answer(writes("Another one."));
  await settled();
  expect(kept().brief).toEqual(OWN);
  // Of what only agents have written the last one is enough.
  expect(texts()).toEqual(["Another one."]);
});

test("written again: what the user has typed is still there", async () => {
  briefs.change("s", { brief: OWN });
  for (const text of ["One.", "Two."]) {
    await begun();
    engine.answer(writes(text));
    await settled();
  }
  expect(kept().brief?.text).toBe("Two.");
  expect(texts()).toEqual(["One.", "My own words."]);

  // Changed, it is the user's as much as the other one.
  const { brief } = kept();
  briefs.change("s", {
    brief: { ...brief, text: "Two, mine.", isChanged: true },
  });
  await begun();
  engine.answer(writes("Three."));
  await settled();
  expect(texts()).toEqual(["Two, mine.", "One.", "My own words."]);
});

test("an empty field that nobody has typed in is no text", async () => {
  briefs.change("s", { brief: undefined, writing: "" });
  await begun();
  expect(kept()).toMatchObject({ isEmpty: true });
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept().brief?.text).toBe("From all of it.");
});

test("stopped before the engine has said which one it is, and after", async () => {
  await begun();
  draft.stop();
  expect(engine.stopped).toEqual([]);
  expect(draft.state().isStopping).toBe(true);
  hears(running());
  expect(engine.stopped).toEqual(["d1"]);
  hears(null);
  engine.answer(stopped);
  await settled();
  expect(kept().brief).toEqual(SAID);
  expect(kept().draft?.end).toMatchObject({ is: "unfinished", why: "stopped" });
  expect(draft.state().isStopping).toBe(false);

  // The next one is another one.
  void draft.write(offerOf("margo"));
  hears(running("margo", "d2"));
  expect(engine.stopped).toEqual(["d1"]);
  draft.stop();
  expect(engine.stopped).toEqual(["d1", "d2"]);
});

test("one of another conversation is no news here", async () => {
  await begun();
  hears(running(), "t");
  expect(draft.state().running).toBeUndefined();
});

test("a refusal says why, and nothing was sent", async () => {
  await begun();
  engine.fail("price_changed");
  await settled();
  expect(kept().draft).toMatchObject({
    asked: undefined,
    end: { is: "refused", code: "price_changed" },
  });
  expect(kept().brief).toEqual(SAID);
  // The next click is a new question.
  await begun();
  expect(kept().draft?.end).toBeUndefined();
  // Somebody else was first.
  engine.fail("draft_running");
  await settled();
  expect(kept().draft?.end).toBeUndefined();
});

test("a build that starts with the other text ends it, and says what it cost", async () => {
  await begun();
  hears(running());
  draft.drop();
  briefs.forget("s");
  expect(engine.stopped).toEqual(["d1"]);
  engine.answer(stopped);
  await settled();
  expect(kept()).toEqual({});
  expect(engine.told).toEqual([{ is: "dropped", agent: "margo", cost: null }]);

  // Also when it was done just then. It is not what the next build begins with.
  briefs.change("s", { brief: SAID });
  await begun();
  draft.drop();
  briefs.forget("s");
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept()).toEqual({});
});

test("nobody pays for what nobody gets: a window that goes", async () => {
  await begun();
  hears(running());
  draft.close();
  expect(engine.stopped).toEqual(["d1"]);
  expect(kept().draft).toMatchObject({
    asked: undefined,
    end: { is: "closed" },
  });
  // The answer comes to nobody.
  engine.answer(writes("From all of it."));
  await settled();
  expect(kept().brief).toEqual(SAID);
});

test("nobody pays for what nobody gets: a page that is gone", async () => {
  engine.page = "gone";
  await begun();
  engine.page = "here";
  engine.running = running();

  // Another page that waits for it is left alone.
  engine.pages = ["here", "gone"];
  const next = new Draft("s", engine, briefs);
  next.want({ thread: undefined, agents: ["margo"] });
  await settled();
  expect(kept().draft?.asked).toBeDefined();
  expect(next.state().running?.id).toBe("d1");
  expect(engine.stopped).toEqual([]);

  engine.pages = ["here"];
  await next.look();
  await settled();
  expect(engine.stopped).toEqual(["d1"]);
  expect(kept().draft).toMatchObject({
    asked: undefined,
    end: { is: "closed" },
  });
});

test("a connection that was lost ends it once there is another one", async () => {
  await begun();
  hears(running());
  engine.isThereAtAll = false;
  engine.fail("connection_lost");
  await settled();
  expect(kept().draft?.end).toMatchObject({ is: "lost" });
  engine.isThereAtAll = true;
  draft.connected();
  expect(engine.stopped).toEqual(["d1"]);
});

test("what came is told to somebody who isn't at the page", async () => {
  engine.seen = false;
  await begun();
  engine.answer(writes("From all of it."));
  await settled();
  await begun();
  engine.fail("daily_stop");
  await settled();
  // Whoever has stopped it knows.
  await begun();
  draft.stop();
  engine.answer(stopped);
  await settled();
  expect(engine.told.map(({ is }) => is)).toEqual(["written", "unfinished"]);
});

test("a message that was deleted for good takes what was written from it along", async () => {
  briefs.change("s", { brief: OWN });
  await begun();
  engine.answer(writes("From all of it."));
  await settled();
  // One that came later isn't in it.
  briefs.forgetMessage("later");
  expect(kept().brief?.text).toBe("From all of it.");
  briefs.forgetMessage("in a thread");
  expect(kept().brief).toEqual(OWN);
  expect(texts()).toEqual([]);

  // The same for one that isn't on the page.
  await begun();
  engine.answer(writes("From all of it."));
  await settled();
  draft.use(kept().draft?.others?.[0] ?? {});
  expect(texts()).toEqual(["From all of it."]);
  briefs.forgetMessage("first");
  expect(kept().brief).toEqual(OWN);
  expect(texts()).toEqual([]);
});

test("whoever watches hears of a change", async () => {
  const told = vi.fn();
  const stop = draft.watch(told);
  await begun();
  expect(told).toHaveBeenCalled();
  stop();
  told.mockClear();
  hears(null);
  expect(told).not.toHaveBeenCalled();
});
