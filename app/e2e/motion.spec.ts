// What moves, and when: once, because of something that the user did or that has just
// come. What was there before stays still, and with Reduce motion everything does.

import type { Page } from "@playwright/test";
import { askDecision, countOn, deskAway } from "./waiting.ts";
import { expect, test, toSize } from "./workspace.ts";

interface Seen {
  moves: string[];
}

/** Everything that begins to move from now on. A change of colour is none. */
const watch = (page: Page) =>
  page.evaluate(() => {
    const seen = window as unknown as Seen;
    seen.moves = [];
    addEventListener("animationstart", ({ animationName }) =>
      seen.moves.push(animationName),
    );
  });
const moved = (page: Page) =>
  page.evaluate(() => {
    const seen = window as unknown as Seen;
    return seen.moves.splice(0);
  });

test("moves_new_session: the box lights up where it is already, each time it is asked for", async ({
  ws,
}) => {
  const { page } = ws;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await ws.talk();
  await ws.open("agents");
  await ws.open("home");
  const box = page.locator(".home-card textarea");
  await expect(box).toBeFocused();
  await watch(page);
  const button = page.getByRole("link", { name: "New session", exact: true });
  for (const _ of ["once", "and again"]) {
    await button.click();
    await expect(box).toBeFocused();
    await expect.poll(() => moved(page)).toEqual(["settles"]);
  }
  // Nothing of it stays, also not for somebody who wants no motion.
  const light = () =>
    page
      .locator(".home-card")
      .evaluate((card) => getComputedStyle(card, "::before").opacity);
  await expect.poll(light).toBe("0");
  // Whoever writes knows where the box is.
  await box.fill("An idea");
  await button.click();
  await box.fill("");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await button.click();
  await expect(box).toBeFocused();
  expect(await light()).toBe("0");
  expect(await moved(page)).toEqual([]);
});

test("moves_agent_chosen: a check comes with the one that was pressed, and nothing beside it moves", async ({
  ws,
}) => {
  const { page } = ws;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await ws.talk();
  await ws.open("agents");
  await watch(page);
  await ws.open("home");
  const agent = page.locator(".agent-choice").first();
  await expect(agent).toHaveAttribute("aria-pressed", "true");
  await expect(agent.locator(".agent-on > .icon")).toBeVisible();
  expect(await moved(page)).not.toContain("is-chosen");
  const wide = async () => (await agent.boundingBox())?.width;
  const before = await wide();
  await agent.click();
  await expect(agent.locator(".agent-on")).toHaveCount(0);
  expect(await wide()).toBe(before);
  await agent.click();
  await expect.poll(() => moved(page)).toEqual(["is-chosen"]);
  expect(await wide()).toBe(before);
});

test("moves_what_waits: the dot fades in when something new waits, and not when it was there before", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await askDecision(ws, desk.session, "Which color?");
  await expect(countOn(page)).toHaveText("1 waiting");
  await page.reload();
  await expect(countOn(page)).toHaveText("1 waiting");
  await expect(countOn(page).locator("[data-new]")).toHaveCount(0);
  await watch(page);
  await askDecision(ws, desk.session, "Which size?");
  await expect(countOn(page)).toHaveText("2 waiting");
  await expect(countOn(page).locator("[data-new]")).toHaveCount(1);
  expect((await moved(page)).filter((name) => name === "comes")).toHaveLength(
    1,
  );
});

test("saved_said: beside what was saved, until somebody types there again", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.answered();
  await ws.open("settings", "you");
  const field = page.getByLabel("Name", { exact: false }).first();
  const place = await field.boundingBox();
  await field.fill("Robin Moss");
  const said = page.locator(".field-saved");
  await expect(said).toHaveCount(0);
  await field.press("Enter");
  await expect(said).toHaveText("Saved");
  expect(await field.boundingBox()).toEqual(place);
  // It is no part of what the field is called.
  await expect(page.getByLabel("Name", { exact: true })).toBeFocused();
  // The same as it was is nothing that has been saved.
  await field.press("End");
  await field.pressSequentially("!");
  await expect(said).toHaveCount(0);
  await field.press("Escape");
  await field.press("Enter");
  await expect(said).toHaveCount(0);
});

test("new_below_counted: who has gone up is told how much has come since, once for each", async ({
  ws,
}) => {
  const { page } = ws;
  await toSize(ws, 1000, 500);
  const { session } = await ws.answered();
  const say = async (text: string, answer: string) => {
    await ws.script([{ text: [answer] }]);
    await ws.call("session.send_message", {
      session_id: session,
      text,
      client_id: crypto.randomUUID(),
    });
    await ws.quiet(session);
  };
  await say("Tell me more", "A line.\n\n".repeat(40));
  await ws.open("projects", "session", session);
  await expect(page.getByText("A line.").last()).toBeInViewport();
  const down = page.locator(".to-end .button");
  await expect(down).toHaveCount(0);
  await page.locator(".log").hover();
  await page.mouse.wheel(0, -400);
  await expect(down).toHaveAccessibleName("Go to the end");
  await say("And?", "That is all.");
  await expect(down).toHaveAccessibleName("Go to the end, 2 new");
  await expect(down).toHaveText("2 new");
  // It is still so for whoever was away in between.
  await ws.open("agents");
  await ws.open("projects", "session", session);
  await expect(down).toHaveAccessibleName("Go to the end, 2 new");
  await down.click();
  await expect(page.getByText("That is all.")).toBeInViewport();
  await expect(down).toHaveCount(0);
  await page.mouse.wheel(0, -400);
  await expect(down).toHaveAccessibleName("Go to the end");
});
