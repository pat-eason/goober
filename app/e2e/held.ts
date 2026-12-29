// Keeping an answer of the engine from the app for a while, so a test can look at
// what the app does before it knows.

import type { Locator } from "@playwright/test";
import { CHANNEL } from "../src/preload/api.ts";
import type { KnownMethod } from "../src/preload/calls.ts";
import type { Goober } from "./goober.ts";
import { expect } from "./workspace.ts";

type Handler = (event: unknown, method: string, params: object) => unknown;

/**
 * The engine does what these calls ask for, and the app hears of it only when it
 * is let through. So a test can do what a user does in between.
 */
export async function holdBack(
  { app, page }: Goober,
  ...methods: KnownMethod[]
) {
  await app.evaluate(
    ({ ipcMain }, [channel, methods]) => {
      // Electron offers no way to put something in front of a handler.
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel);
      if (real === undefined) throw new Error("nobody answers the page");
      const waiting: (() => void)[] = [];
      let isOver = false;
      all.set(channel, async (event, method, params) => {
        const answer = await real(event, method, params);
        // One can still be with the engine when the others are let through.
        if (!isOver && methods.includes(method))
          await new Promise<void>((pass) => waiting.push(pass));
        return answer;
      });
      const letThrough = () => {
        isOver = true;
        all.set(channel, real);
        for (const pass of waiting) pass();
      };
      Object.assign(globalThis, { held: { waiting, letThrough } });
    },
    [CHANNEL.invoke, methods as string[]] as const,
  );
  type Held = { held: { waiting: unknown[]; letThrough: () => void } };
  const waiting = () =>
    app.evaluate(() => (globalThis as unknown as Held).held.waiting.length);
  return {
    /** Resolves once the engine has done so many of them. */
    async isHeld(count = 1): Promise<void> {
      await expect.poll(waiting).toBe(count);
    },
    /** The same for what a page asks for again whenever it hears of something. */
    async isAsked(): Promise<void> {
      await expect.poll(waiting).toBeGreaterThan(0);
    },
    letThrough: () =>
      app.evaluate(() => (globalThis as unknown as Held).held.letThrough()),
    /** The app has heard of all of it, and has drawn what came of it. */
    async isOver(): Promise<void> {
      await page.evaluate(async () => {
        await window.goober.invoke("engine.ping");
        await new Promise(requestAnimationFrame);
        await new Promise(requestAnimationFrame);
      });
    },
  };
}

/** How often the app asks the engine for any of these from now on. */
export async function countCalls(
  { app }: Goober,
  ...methods: KnownMethod[]
): Promise<() => Promise<number>> {
  await app.evaluate(
    ({ ipcMain }, [channel, methods]) => {
      const { _invokeHandlers: all } = ipcMain as unknown as {
        _invokeHandlers: Map<string, Handler>;
      };
      const real = all.get(channel);
      if (real === undefined) throw new Error("nobody answers the page");
      const counted = { calls: 0 };
      all.set(channel, (event, method, params) => {
        if (methods.includes(method)) counted.calls += 1;
        return real(event, method, params);
      });
      Object.assign(globalThis, { counted });
    },
    [CHANNEL.invoke, methods as string[]] as const,
  );
  type Counted = { counted: { calls: number } };
  return () =>
    app.evaluate(() => (globalThis as unknown as Counted).counted.calls);
}

/**
 * Click on `where` when somebody else was faster: the engine has done it, and
 * this page still shows what was before.
 */
export async function clickAfter(
  goober: Goober,
  somebody: () => Promise<unknown>,
  where: Locator,
): Promise<void> {
  // What the page asks for once it hears that something has changed.
  const news = await holdBack(goober, "tasks.list", "session.get");
  await somebody();
  await where.click();
  await news.letThrough();
}
