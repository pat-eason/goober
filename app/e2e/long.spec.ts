// A session with thousands of messages, and a reply of thousands of pieces. What
// counts is how much work the page does for it: elements that are there, and
// elements that are touched. Never how long it takes.

import type { Message } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { StubEngine } from "../src/main/engine/testing/stub-engine.ts";
import { expect, type Goober, test } from "./goober.ts";

const COUNT = 5_000;
/** Messages that can be in the page: three pages, or what is around the view. */
const MOST = 180;

/** An engine with one long session. It answers what the chat asks. */
class LongTalk {
  seq = COUNT + 10;
  /** Whether a purge has reached all files. */
  finished = false;
  readonly all: Message[];
  stub!: StubEngine;

  constructor() {
    this.all = Array.from({ length: COUNT }, (_, at) => this.#message(at + 1));
  }

  static async start(dir: string): Promise<LongTalk> {
    const talk = new LongTalk();
    talk.stub = await StubEngine.start(dir, {
      request(client, { id, method, params }) {
        const found = talk.#answer(method, (params ?? {}) as Params);
        if (found === undefined) client.fail(id, "unknown_method");
        else client.answer(id, found);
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
      created_at: 1_700_000_000_000 + place * 1_000,
      place,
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
        return { burst_ask: "off", daily_stop: "off" };
      case "usage.today":
        return { spent_micro_usd: 0, reserved_micro_usd: 0, unpriced: 0 };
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
      case "message.get": {
        const value = this.all.find(({ id }) => id === params.id);
        return value && { seq, value };
      }
      case "message.purge": {
        for (const message of this.all)
          if (message.id === params.id) message.body = "purged";
        const copy = (kind: string) => ({ kind, id: kind, session_id: "s" });
        const copies = ["recap", "recap", "brief", "of the future"].map(copy);
        const value = {
          finished: this.finished,
          blocked_by: this.finished ? null : "database_in_use",
          copies,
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
  before?: number;
  limit?: number;
}

async function openTalk(goober: Goober): Promise<Page> {
  const page = await goober.launch();
  await page.evaluate(() => {
    location.hash = "#/projects/session/s";
  });
  await expect(page.getByText(`Message number ${COUNT}`)).toBeVisible();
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
      const first = log.querySelector(".chunk > [data-message]:first-child");
      // It was far away until now, and comes into the page with the next frame.
      if (first === null || first.parentElement !== log.querySelector(".chunk"))
        await frame();
      else if (log.querySelector(".log-earlier") === null) return undefined;
      else {
        const before = first.getBoundingClientRect().top - edge;
        while (log.scrollTop === 0) await frame();
        return first.getBoundingClientRect().top - edge - before;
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

test("what a deleted message left behind is counted by the engine", async ({
  goober,
}) => {
  const talk = await LongTalk.start(goober.dir);
  const page = await openTalk(goober);
  const last = page.locator(`[data-message="m${COUNT}"]`);
  await last.hover();
  await last.getByRole("button", { name: "Delete this message" }).click();
  await page.getByRole("button", { name: "Delete it for good" }).click();
  const result = last.locator("[data-purged]");
  await expect(result).toContainText(
    "Not finished yet, because something is still reading Goober's files",
  );
  await expect(result.locator("li")).toHaveText([
    "2 recaps of threads",
    "1 instruction to a coding run",
    "1 other text",
  ]);
  talk.finished = true;
  await result.getByRole("button", { name: "Look again" }).click();
  await expect(result).toContainText("is deleted for good");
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
  expect(await last.locator("p").count()).toBe(paragraphs + 2);
  await goober.close();
  await talk.stub.stop();
});
