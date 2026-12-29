// A session with thousands of messages, and a reply of thousands of pieces. What
// counts is how much work the page does for it: elements that are there, and
// elements that are touched. Never how long it takes.

import type { ContextReading, Message } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { StubEngine } from "../src/main/engine/testing/stub-engine.ts";
import { expect, type Goober, test } from "./goober.ts";

const COUNT = 5_000;
/** Messages that can be in the page: three pages, or what is around the view. */
const MOST = 180;

/** An engine with one long session. It answers what the chat asks. */
class LongTalk {
  seq = COUNT + 10;
  /** Parts that were asked for, while a test holds them back. */
  held: (() => void)[] | undefined;
  /** It holds the newest part, and not the earlier ones. */
  holdsFirst = false;
  /** Whether a purge has reached all files. */
  finished = false;
  /** What each purge was asked to do with the copies. */
  readonly purges: unknown[] = [];
  /** How much the agent has to read. Without it nobody can tell. */
  tokens: number | undefined;
  readonly all: Message[];
  stub!: StubEngine;

  constructor() {
    this.all = Array.from({ length: COUNT }, (_, at) => this.#message(at + 1));
  }

  static async start(dir: string): Promise<LongTalk> {
    const talk = new LongTalk();
    talk.stub = await StubEngine.start(dir, {
      request(client, { id, method, params = {} }) {
        const answer = () => {
          const found = talk.#answer(method, params as Params);
          if (found === undefined) client.fail(id, "unknown_method");
          else client.answer(id, found);
        };
        const { before, limit } = params as Params;
        const isFirst = before === undefined;
        if (
          talk.held &&
          method === "message.list" &&
          // Home asks for messages as well, and doesn't say how many.
          limit !== undefined &&
          isFirst === talk.holdsFirst
        )
          talk.held.push(answer);
        else answer();
      },
    });
    return talk;
  }

  #message(place: number): Message {
    const isAgent = place % 2 === 0;
    // Of different heights, as they are.
    const more = "\n\nAnother line that says a little more.".repeat(place % 7);
    return {
      id: `m${place}`,
      session_id: "s",
      thread_id: null,
      burst_id: `b${Math.ceil(place / 2)}`,
      kind: "chat",
      author: isAgent ? "agent" : "user",
      agent_id: isAgent ? "a" : null,
      body: { text: `Message number ${place}${more}` },
      state: "complete",
      note: null,
      end: null,
      short_reason: null,
      context: null,
      cost: isAgent ? { micro_usd: 1_000, basis: "measured" } : null,
      via_assistant: false,
      // Over many days, so that there are lines between them.
      created_at: 1_700_000_000_000 + place * 600_000,
      place,
      merge: null,
      decision: null,
    };
  }

  /** Begin a reply, as the engine tells about it. */
  begin(): Message {
    const reply: Message = {
      ...this.#message(this.all.length + 1),
      author: "agent",
      agent_id: "a",
      body: { text: "" },
      state: "streaming",
      cost: null,
    };
    this.all.push(reply);
    this.tell("turn.started", reply.id);
    return reply;
  }

  /** How often it was asked how full the agents are. */
  get readings(): number {
    return this.stub.clients
      .flatMap(({ requests }) => requests)
      .filter(({ method }) => method === "context.meter").length;
  }

  tell(kind: string, id: string): void {
    this.seq++;
    for (const follower of this.stub.followers())
      follower.push({
        push: "event",
        seq: this.seq,
        ts: 0,
        actor: "system",
        kind,
        entity_type: "message",
        entity_id: id,
        data: { session_id: "s", thread_id: null },
      });
  }

  piece(reply: Message, text: string): void {
    const body = reply.body as { text: string };
    const payload = {
      session_id: "s",
      thread_id: null,
      message_id: reply.id,
      at: body.text.length,
      text,
    };
    body.text += text;
    for (const follower of this.stub.followers())
      follower.push({ push: "live", kind: "message.delta", payload });
  }

  #answer(method: string, params: Params): object | undefined {
    const { seq } = this;
    const page = (items: object[]) => ({ seq, items, next: null });
    const look = { purpose: null, color: "rose", icon: "cart" };
    const text = (text: string) => ({ text });
    switch (method) {
      case "profile.get":
        return { seq, value: { name: null, call_me: null, about: null } };
      case "settings.get":
        return { seq, value: {} };
      case "limits.get":
      case "limits.get_plan":
        return { burst_ask: "off", daily_stop: "off" };
      case "usage.today":
        return {
          spent_micro_usd: 0,
          reserved_micro_usd: 0,
          unpriced: 0,
          plan_requests: 0,
        };
      case "agent.list":
        return page([
          {
            id: "a",
            handle: text("margo"),
            name: text("Margo"),
            provider: "anthropic",
            model: "some-model",
            archived: false,
          },
        ]);
      case "channel.list":
        return page([
          {
            ...look,
            id: "c",
            name: text("Growth"),
            agents: ["a"],
            lead: "a",
            archived: false,
          },
        ]);
      case "project.list":
        return page([
          {
            ...look,
            id: "p",
            channel_id: "c",
            name: text("checkout"),
            coding_tool: null,
            state: "open",
            agents: [],
            workspace: {
              id: "w",
              kind: "folder",
              state: "ready",
              path: text("/shop"),
              branch: null,
              repository_id: null,
            },
          },
        ]);
      case "session.list":
        return page([
          {
            id: "s",
            project_id: "p",
            title: text("A long one"),
            state: "open",
            agents: ["a"],
            lead: "a",
            created_at: 1_700_000_000_000,
          },
        ]);
      case "message.list": {
        const { before = Infinity, limit = 200 } = params;
        const placed = this.all.filter(({ place }) => (place ?? 0) < before);
        const messages = placed.slice(-limit);
        const first = messages[0]?.place ?? null;
        const earlier = placed.length > messages.length ? first : null;
        return { seq, messages, earlier, waiting: [], burst: null };
      }
      case "context.meter": {
        const { tokens } = this;
        if (tokens === undefined) return undefined;
        const reading: ContextReading = {
          agent_id: "a",
          provider: "anthropic",
          model: "some-model",
          window: 1_000_000,
          tokens,
          basis: "estimate",
          count: null,
          last_reply: null,
          nearly_full: tokens >= 800_000,
          parts: {
            instructions: 0,
            profile: 0,
            conversation: tokens,
            threads: 0,
            plan: 0,
          },
        };
        return { seq, value: { agents: [reading] } };
      }
      case "work_layout.get": {
        const tab = { id: "t", kind: "session", ref: "s", flags: null };
        const layout = { stack: { id: "k", tabs: [tab], active: tab.id } };
        const place = { session: "s" };
        return { place, version: 0, layout, drawer: null, files: [] };
      }
      case "work_layout.marks":
        return [];
      case "message.get": {
        const value = this.all.find(({ id }) => id === params.id);
        return value && { seq, value };
      }
      case "message.purge": {
        for (const message of this.all)
          if (message.id === params.id) message.body = "purged";
        this.purges.push(params.copies);
        const copy = (kind: string) => ({ kind, id: kind, session_id: "s" });
        const made = ["merge", "merge", "of the future"];
        const kinds = [...(params.copies ? [] : made), "brief", "thread"];
        const value = {
          finished: this.finished,
          blocked_by: this.finished ? null : "database_in_use",
          copies: kinds.map(copy),
        };
        return { seq, value };
      }
      case "events.subscribe":
        return { seq };
      default:
        return undefined;
    }
  }
}

interface Params {
  id?: string;
  copies?: boolean;
  before?: number;
  limit?: number;
}

async function openTalk(goober: Goober, old?: Page): Promise<Page> {
  const page = old ?? (await goober.launch());
  await page.evaluate(() => {
    location.hash = "#/projects/session/s";
  });
  // It is there a moment before the view has gone to it. Whoever goes up before
  // that has gone nowhere.
  await expect(page.getByText(`Message number ${COUNT}`)).toBeInViewport();
  return page;
}

const count = (page: Page) =>
  page.evaluate(() => ({
    messages: document.querySelectorAll("[data-message]").length,
    elements: document.querySelectorAll(".log *").length,
  }));

/**
 * To the very top, and wait there until the part before it has come. Says how
 * far the message that was first has moved by that, and undefined at the
 * beginning of the session.
 */
const toTop = (page: Page): Promise<number | undefined> =>
  page.locator(".log").evaluate(async (log) => {
    const frame = () => new Promise(requestAnimationFrame);
    const edge = log.getBoundingClientRect().top;
    for (;;) {
      log.scrollTop = 0;
      const first = log.querySelector<HTMLElement>(".chunk > [data-message]");
      // It was far away until now, and comes into the page with the next frame.
      if (first === null || first.parentElement !== log.querySelector(".chunk"))
        await frame();
      else if (log.querySelector(".log-earlier") === null) return undefined;
      else {
        const before = first.getBoundingClientRect().top - edge;
        while (log.scrollTop === 0) await frame();
        // Its part can have left the page and come back, with a new element.
        // The old one is nowhere, and would be measured as having moved.
        const same = `[data-message="${first.dataset.message}"]`;
        for (;;) {
          const now = log.querySelector(same);
          if (now) return now.getBoundingClientRect().top - edge - before;
          await frame();
        }
      }
    }
  });

test("long_session: only what is near the view is in the page, and nothing jumps", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  const first = await count(page);
  expect(first.messages).toBeLessThanOrEqual(60);

  // All the way up, always to the very top, where the next part is put in.
  let most = first;
  for (;;) {
    const moved = await toTop(page);
    if (moved === undefined) break;
    // What was read is where it was.
    expect(Math.abs(moved)).toBeLessThanOrEqual(1);
    const now = await count(page);
    if (now.elements > most.elements) most = now;
  }
  expect(most.messages).toBeLessThanOrEqual(MOST);
  expect(most.elements).toBeLessThan(MOST * 25);
  await expect(page.getByText("Message number 1", { exact: true })).toHaveCount(
    1,
  );

  // Back down in one go, and the end is there, with as little around it.
  await page.getByRole("button", { name: "Go to the end" }).click();
  await expect(
    page.getByText(`Message number ${COUNT}`, { exact: true }),
  ).toBeVisible();
  await expect
    .poll(async () => (await count(page)).messages)
    .toBeLessThanOrEqual(MOST);
  await goober.close();
  await talk.stub.stop();
});

test("who goes up in the moment in which it opens is not taken back down", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  talk.held = [];
  talk.holdsFirst = true;
  const page = await goober.launch();
  await page.evaluate(() => {
    location.hash = "#/projects/session/s";
  });
  await expect.poll(() => talk.held?.length).toBe(1);
  const log = page.locator(".log");
  // Right after the app has gone to the end, before the next frame.
  await log.evaluate((log) => {
    const content = log.querySelector(".log-content") as Element;
    const up = new ResizeObserver(() => {
      if (log.scrollTop === 0) return;
      log.scrollTop = 0;
      up.disconnect();
    });
    up.observe(content);
  });
  const { held } = talk;
  talk.held = undefined;
  for (const answer of held) answer();
  await expect(page.locator("[data-message]").first()).toBeAttached();
  await expect(
    page.getByRole("button", { name: "Go to the end" }),
  ).toBeVisible();
  // Anything that changes a height, such as a larger text.
  await page.evaluate(() =>
    document.documentElement.style.setProperty("--text-scale", "1.2"),
  );
  // The part before it has come, or several.
  await expect.poll(() => page.locator(".chunk").count()).toBeGreaterThan(3);
  const fromEnd = () =>
    log.evaluate((log) => log.scrollHeight - log.clientHeight - log.scrollTop);
  expect(await fromEnd()).toBeGreaterThan(1_000);

  // The same once more, with a height that changes before the app has heard
  // that somebody scrolled. The event is kept from it for that long.
  await page.getByRole("button", { name: "Go to the end" }).click();
  await expect.poll(fromEnd).toBeLessThan(8);
  await log.evaluate(async (log) => {
    const keep = (event: Event) => event.stopImmediatePropagation();
    window.addEventListener("scroll", keep, true);
    const resized = new Promise<void>((resolve) => {
      let times = 0;
      const each = new ResizeObserver(() => {
        // Once when it begins, and once for the change.
        if (++times === 2) resolve();
      });
      each.observe(log.querySelector(".log-content") as Element);
    });
    await new Promise(requestAnimationFrame);
    log.scrollTop -= 3_000;
    document.documentElement.style.setProperty("--text-scale", "1.3");
    await resized;
    window.removeEventListener("scroll", keep, true);
  });
  expect(await fromEnd()).toBeGreaterThan(1_000);
  await goober.close();
  await talk.stub.stop();
});

/** What the next test does to the page, to have two things in one step. */
interface Slow extends Window {
  /** Say of the first part that it is far away, and draw nothing yet. */
  farAway(): void;
  goOn(): void;
}

test("nothing jumps when what is read leaves the page in that moment", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  talk.held = [];
  let page = await goober.launch();
  // On a busy machine the browser tells late that a part is far away. Here it
  // always does: with the part before it, in one drawing.
  await page.context().addInitScript(() => {
    const tell: ((entries: unknown[]) => void)[] = [];
    window.IntersectionObserver = class extends IntersectionObserver {
      constructor(
        done: IntersectionObserverCallback,
        options?: IntersectionObserverInit,
      ) {
        super(done, options);
        tell.push((entries) =>
          done(entries as IntersectionObserverEntry[], this),
        );
      }
    };
    // With this React puts off what is not urgent.
    const { postMessage } = MessagePort.prototype;
    let waiting: (() => void)[] | undefined;
    MessagePort.prototype.postMessage = function (
      this: MessagePort,
      ...rest: unknown[]
    ) {
      const send = () => Reflect.apply(postMessage, this, rest);
      if (waiting) waiting.push(send);
      else send();
    };
    Object.assign(window, {
      farAway() {
        waiting = [];
        const target = document.querySelector(".chunk");
        for (const each of tell) each([{ target, isIntersecting: false }]);
      },
      goOn() {
        const all = waiting ?? [];
        waiting = undefined;
        for (const send of all) send();
      },
    });
  });
  await page.reload();
  page = await openTalk(goober, page);
  const log = page.locator(".log");
  const first = page.locator(".chunk").first();
  const ask = async () => {
    await log.evaluate((log) => {
      log.scrollTop = 0;
    });
    return talk.held?.length;
  };
  await expect.poll(ask).toBe(1);
  await expect(first.locator("[data-message]").first()).toBeVisible();
  const before = (await first.boundingBox())?.y as number;
  const mine = await first.elementHandle();

  await page.evaluate(() => (window as unknown as Slow).farAway());
  const { held } = talk;
  talk.held = [];
  for (const answer of held) answer();
  await expect(page.locator(".chunk")).toHaveCount(6);
  await page.evaluate(() => (window as unknown as Slow).goOn());
  const after = (await mine?.boundingBox())?.y as number;
  expect(Math.abs(after - before)).toBeLessThanOrEqual(1);
  await goober.close();
  await talk.stub.stop();
});

test("nearly_full: a new session is suggested when little room is left", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  const full = page.locator('[data-bar="nearly-full"]');
  const tell = (tokens: number, nearly_full: boolean) => {
    const message = talk.all.at(-1) as Message;
    message.context = { tokens, window: 1_000_000, nearly_full };
    talk.tell("message.completed", message.id);
  };
  tell(500_000, false);
  await expect(full).toHaveCount(0);
  tell(823_000, true);
  await expect(full).toContainText(/takes up 82% of what .*Margo.* can read/);
  await expect(full.getByRole("link")).toHaveAttribute(
    "href",
    "#/projects/new-session/p",
  );
  await goober.close();
  await talk.stub.stop();
});

test("context_asked_rarely: not for a key, a piece of a reply or a session out of sight", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  talk.tokens = 620_000;
  const page = await openTalk(goober);
  const number = page.locator(".session-header .context-number");
  await expect(number).toHaveText("62%");
  /**
   * How often it was asked, once everything that happened so far has led to a
   * question if it ever does. The app waits a little before it asks, so a timer
   * that begins after that and takes longer ends after it, on any machine. The
   * calls before and after it pass what goes the same way.
   */
  const asked = async () => {
    await page.evaluate(async () => {
      await window.goober.invoke("profile.get", {});
      await new Promise((resolve) => setTimeout(resolve, 600));
      await window.goober.invoke("profile.get", {});
    });
    return talk.readings;
  };
  const before = await asked();
  talk.tokens = 630_000;
  const reply = talk.begin();
  await expect(number).toHaveText("63%");
  expect(await asked()).toBe(before + 1);

  await page
    .getByRole("textbox", { name: /^Message/ })
    .pressSequentially("What if nobody comes to the party? ".repeat(5));
  for (let piece = 0; piece < 300; piece++) {
    talk.piece(reply, `${piece} `);
    if (piece % 20 === 0) talk.tell("message.part_saved", reply.id);
  }
  await expect(page.getByText(/298 299/)).toBeVisible();
  expect(await asked()).toBe(before + 1);
  talk.tokens = 640_000;
  // All of them at once are worth one question.
  for (let time = 0; time < 5; time++) talk.tell("message.completed", reply.id);
  await expect(number).toHaveText("64%");
  expect(await asked()).toBeLessThanOrEqual(before + 3);

  // Nobody sees it, so nobody asks, however much happens there.
  await page.evaluate(() => {
    location.hash = "#/projects";
  });
  await expect(page.locator(".session-header")).toHaveCount(0);
  const seen = await asked();
  talk.tokens = 830_000;
  for (let time = 0; time < 50; time++)
    talk.tell("message.completed", reply.id);
  expect(await asked()).toBe(seen);
  await openTalk(goober, page);
  await expect(number).toHaveText("83%");
  expect(await asked()).toBe(seen + 1);
  await goober.close();
  await talk.stub.stop();
});

test("purge_copies_dialog: what can go is offered, and what stays is named", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  const last = page.locator(`[data-message="m${COUNT}"]`);
  await last.hover();
  await last.getByRole("button", { name: "Delete this message" }).click();
  await page.getByRole("button", { name: "Delete it for good" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText(
    "Not finished yet, because something is still reading Goober's files",
  );
  const [going, staying] = [
    dialog.locator("ul").first(),
    dialog.locator("ul").last(),
  ];
  await expect(going.locator("li")).toHaveText([
    "2 recaps that threads came back with",
    "1 other text",
  ]);
  await expect(dialog).toContainText("These can repeat it as well, and stay:");
  await expect(staying.locator("li")).toHaveText([
    "1 instruction to a coding run",
    "1 thread, with everything said in it",
  ]);
  await expect(dialog).toContainText("so Goober keeps them");
  talk.finished = true;
  await dialog.getByRole("button", { name: "Look again" }).click();
  await expect(dialog).toContainText("is deleted for good");
  expect(talk.purges).toEqual([false, false]);
  await dialog.getByRole("button", { name: "Delete these too" }).click();
  // Only what the engine keeps is left, and there is nothing more to offer.
  await expect(dialog.locator("li")).toHaveText([
    "1 instruction to a coding run",
    "1 thread, with everything said in it",
  ]);
  await expect(
    dialog.getByRole("button", { name: "Delete these too" }),
  ).toHaveCount(0);
  expect(talk.purges).toEqual([false, false, true]);
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(dialog).toHaveCount(0);
  await goober.close();
  await talk.stub.stop();
});

test("a page that fell behind gets the conversation again, with what is gone", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  // Also what was loaded before, of which no event will tell.
  await toTop(page);
  for (const message of talk.all) message.body = "purged";
  talk.seq = 3;
  for (const follower of talk.stub.followers())
    follower.push({ push: "resync_required" });
  await expect(page.locator("main")).not.toContainText("Message number");
  await expect(
    page.getByText("What was said here was deleted").first(),
  ).toBeAttached();
  await toTop(page);
  await expect(page.locator("main")).not.toContainText("Message number");
  await goober.close();
  await talk.stub.stop();
});

test("long_reply: a piece of a reply touches its own message and nothing else", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  const reply = talk.begin();
  const last = page.locator(`[data-message="${reply.id}"]`);
  await expect(last).toBeVisible();
  await page.locator(".log").evaluate((log) => {
    const work = {
      added: 0,
      removed: 0,
      changes: 0,
      elsewhere: [] as string[],
    };
    Object.assign(window, { work });
    new MutationObserver((all) => {
      for (const { target, addedNodes, removedNodes } of all) {
        work.changes++;
        work.added += addedNodes.length;
        work.removed += removedNodes.length;
        const element =
          target instanceof Element ? target : target.parentElement;
        const message = element?.closest<HTMLElement>("[data-message]");
        const id = message?.dataset.message;
        if (id !== "m5001") work.elsewhere.push(element?.className ?? "");
      }
    }).observe(log, { childList: true, subtree: true, characterData: true });
  });
  const PIECES = 4_000;
  const paragraphs = 400;
  for (let i = 1; i <= PIECES; i++)
    talk.piece(reply, i % (PIECES / paragraphs) === 0 ? ".\n\n" : `word${i} `);
  talk.piece(reply, "The end");
  await expect(last).toContainText("The end");
  const work = () =>
    page.evaluate(
      () =>
        (
          window as unknown as {
            work: {
              added: number;
              removed: number;
              changes: number;
              elsewhere: string[];
            };
          }
        ).work,
    );
  const { added, removed, elsewhere } = await work();
  // Only that messages are taken out which are far from the end by now, each once.
  expect([...new Set(elsewhere)].filter((each) => each !== "chunk")).toEqual(
    [],
  );
  // Each paragraph is put in once, with its text, and stays.
  expect(added).toBeLessThanOrEqual(2 * paragraphs + 10);
  expect(removed).toBeLessThanOrEqual(60 + 2);

  // When it ends, the cost is put in below it. The text is not drawn again.
  const text = (reply.body as { text: string }).text;
  Object.assign(reply, {
    state: "complete",
    body: { text },
    cost: { micro_usd: 1_000, basis: "measured" },
  });
  talk.tell("message.completed", reply.id);
  await expect(last).toHaveAttribute("data-state", "complete");
  await expect(last.locator(".message-cost")).toBeVisible();
  const after = await work();
  expect(after.added - added).toBeLessThan(10);
  // And the end, which is one of its own.
  expect(await last.locator(".text p").count()).toBe(paragraphs + 1);
  await goober.close();
  await talk.stub.stop();
});

test("find_in_conversation: all of it, and only what somebody goes to comes into the page", async ({
  goober,
}) => {
  await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  await page.keyboard.press("Meta+f");
  const box = page.getByRole("search", { name: "Find" });
  await expect(box.getByRole("textbox")).toBeFocused();
  await page.keyboard.type("message number 123");
  // 123, 1230 to 1239, and none of them is loaded.
  const said = box.getByRole("status");
  await expect(said).toHaveText("11 of 11");
  await expect(page.getByText("Message number 1239")).toBeInViewport();
  await page.keyboard.press("Enter");
  await expect(said).toHaveText("10 of 11");
  await expect(page.getByText("Message number 1238")).toBeInViewport();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(said).toHaveText("1 of 11");
  await expect(
    page.getByText("Message number 123", { exact: true }),
  ).toBeInViewport();
  expect((await count(page)).messages).toBeLessThanOrEqual(MOST);
  await page.keyboard.press("Escape");
  const left = await page.evaluate(() =>
    ["found", "found-front"].map((it) => CSS.highlights.get(it)?.size),
  );
  expect(left).toEqual([0, 0]);
});
