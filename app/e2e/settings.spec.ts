import type { Page } from "@playwright/test";
import { Installed } from "./stand-ins.ts";
import { expect, expectReachable, test, violations } from "./workspace.ts";

/** A model that comes with a price, and one that nobody has heard of. */
const KNOWN = "claude-opus-5-5";
const UNKNOWN = "accounts/fireworks/models/brand-new";

/** The two that count dollars. */
const askField = (page: Page) =>
  page.getByRole("textbox", { name: "Ask me after, dollars for one message" });
const dayField = (page: Page) =>
  page.getByRole("textbox", { name: "Stop after, dollars a day" });

test("limits_settings: what is saved is what the engine has, from the next call on", async ({
  ws,
}) => {
  await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { page } = ws;
  await ws.open("settings", "limits");
  const day = dayField(page);
  await expect(day).toHaveValue("10.00");
  await expect(askField(page)).toHaveValue("2.00");

  // Nothing at all may be spent, so a test is not sent.
  await day.fill("0");
  await day.press("Enter");
  await expect(day).toHaveValue("0.00");
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: { micro_usd: 2_000_000 },
    daily_stop: { micro_usd: 0 },
  });
  await ws.open("settings", "keys");
  const row = page.locator('[data-setting-id="keys.anthropic"]');
  await row.getByRole("button", { name: "Test Anthropic" }).click();
  await expect(row.getByRole("alert")).toContainText("limit for today");
  expect(await ws.requests()).toEqual([]);

  // An amount that has no exact decimal number.
  await ws.open("settings", "limits");
  await day.fill("4.35");
  await day.blur();
  await expect(day).toHaveValue("4.35");
  await expect
    .poll(async () => (await ws.call("limits.get", {})).daily_stop)
    .toEqual({ micro_usd: 4_350_000 });
  await ws.open("settings", "keys");
  await ws.script([{ text: ["Hello"] }]);
  await row.getByRole("button", { name: "Test Anthropic" }).click();
  await expect(row.getByRole("status")).toHaveText("It works");
  expect(await ws.requests()).toHaveLength(1);

  // Off takes the amount away, and the app remembers none.
  await ws.open("settings", "limits");
  const box = page.getByRole("checkbox", { name: /^Stop after/ });
  await box.click();
  await expect(box).not.toBeChecked();
  await expect(day).toHaveValue("");
  await expect(day).toBeDisabled();
  expect((await ws.call("limits.get", {})).daily_stop).toBe("off");
  await page.getByRole("checkbox", { name: /^Ask me after/ }).click();
  await expect(page.getByText("nothing stops spending")).toBeVisible();

  // Turning it on again waits for an amount. The app does not fill one in.
  await box.click();
  await expect(day).toBeFocused();
  await expect(day).toHaveValue("");
  expect((await ws.call("limits.get", {})).daily_stop).toBe("off");
  await day.fill("12");
  await day.press("Enter");
  await expect(day).toHaveValue("12.00");
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: "off",
    daily_stop: { micro_usd: 12_000_000 },
  });

  // What is no amount is not guessed at, and not stored.
  for (const wrong of ["2,50", "-1", "1e3", "", "1000001", "0.0000001"]) {
    await day.fill(wrong);
    await day.press("Enter");
    await expect(page.getByRole("alert")).toContainText("Enter an amount");
  }
  expect((await ws.call("limits.get", {})).daily_stop).toEqual({
    micro_usd: 12_000_000,
  });
});

test("limits_redirect: nothing that costs money starts before both are chosen", async ({
  ws,
}) => {
  const { page } = ws;
  const { agent } = await ws.call("agent.create", {
    handle: "margo",
    name: "Margo",
    provider: "anthropic",
    model: KNOWN,
  });
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { project } = await ws.project([agent.id]);
  const session = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });

  const address = () => page.evaluate(() => location.hash);
  const choose = page.getByText("choose both limits");
  const [ask, day] = [askField(page), dayField(page)];
  const none = { burst_ask: null, daily_stop: null };
  await ws.open("settings", "keys");
  await page.getByRole("button", { name: "Test Anthropic" }).click();
  // Two amounts to begin with, which are only an offer until the click.
  await expect(ask).toHaveValue("2.00");
  await expect(day).toHaveValue("10.00");
  await page.getByRole("link", { name: "Not now" }).click();
  await expect(page.locator("main h1")).toHaveText("Models and keys");
  expect(await ws.call("limits.get", {})).toEqual(none);

  // In the settings neither has an amount that the app thought of.
  await ws.open("settings", "limits");
  for (const none of [ask, day]) {
    await expect(none).toHaveValue("");
    await expect(none).toHaveAccessibleDescription("Not chosen yet");
  }
  expect(await ws.call("limits.get", {})).toEqual(none);

  // The same for a conversation, also when only one of them is missing.
  await page.getByRole("button", { name: "No limit" }).first().click();
  await expect(
    page.getByRole("checkbox", { name: /^Ask me after/ }),
  ).not.toBeChecked();
  await page.evaluate((id) => {
    location.hash = `#/projects/session/${id}`;
  }, session.id);
  await expect(choose).toBeVisible();
  await expect(day).toBeFocused();
  expect(await ws.requests()).toEqual([]);

  // With both chosen there is a way back to where the user wanted to go.
  await day.fill("10");
  await page.getByRole("button", { name: "Set", exact: true }).first().click();
  await page.getByRole("link", { name: "Go back to where you were" }).click();
  await expect(page.locator("main h1")).toHaveText("Payment step");
  expect(await address()).toBe(`#/projects/session/${session.id}`);
  expect(await ws.call("limits.get", {})).toEqual({
    burst_ask: "off",
    daily_stop: { micro_usd: 10_000_000 },
  });
  expect(await ws.requests()).toEqual([]);
});

/**
 * Where a text can be found in the page: its markup, what its fields hold, and
 * everything that can be reached from the window and the elements, which
 * includes the state of every component.
 */
const findInPage = (page: Page, text: string): Promise<string[]> =>
  page.evaluate((text) => {
    const found: string[] = [];
    if (document.documentElement.outerHTML.includes(text)) found.push("markup");
    const seen = new Set<object>();
    const open: [string, object][] = [["window", window]];
    for (const each of document.querySelectorAll("*")) open.push(["", each]);
    for (let next = open.pop(); next; next = open.pop()) {
      const [path, thing] = next;
      if (seen.has(thing)) continue;
      seen.add(thing);
      if (thing instanceof Map || thing instanceof Set)
        for (const each of thing.entries()) open.push([`${path}[]`, each]);
      for (const key of Reflect.ownKeys(thing)) {
        let value: unknown;
        try {
          value = Reflect.get(thing, key);
        } catch {
          continue;
        }
        const place = `${path}.${String(key)}`;
        if (typeof value === "string" && value.includes(text))
          found.push(place);
        if (
          value !== null &&
          (typeof value === "object" || typeof value === "function")
        )
          open.push([place, value]);
      }
      if (thing instanceof HTMLInputElement && thing.value.includes(text))
        found.push(`${path} value`);
    }
    return found;
  }, text);

/** Whether the memory of the page holds a text anywhere, garbage left out. */
async function isInMemory(page: Page, text: string): Promise<boolean> {
  const tools = await page.context().newCDPSession(page);
  let snapshot = "";
  tools.on("HeapProfiler.addHeapSnapshotChunk", ({ chunk }) => {
    snapshot += chunk;
  });
  await tools.send("HeapProfiler.collectGarbage");
  await tools.send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
  await tools.detach();
  return snapshot.includes(text);
}

test("key_never_rendered: a key goes into the call and stays nowhere else", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  await ws.open("settings", "keys");
  const row = page.locator('[data-setting-id="keys.anthropic"]');
  const add = row.getByRole("button", { name: "Add key for Anthropic" });
  const field = row.getByLabel("Anthropic key", { exact: true });
  await add.click();
  await expect(field).toBeFocused();
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toHaveAttribute("autocomplete", "off");
  await expect(field).toHaveValue("");

  // So that finding nothing later on says something.
  const refused = "canary-refused with-a-space";
  await page.keyboard.type(refused);
  expect(await findInPage(page, "canary-refused")).not.toEqual([]);
  await page.keyboard.press("Enter");
  await expect(row.getByRole("alert")).toContainText("Not saved");
  await expect(field).toHaveValue("");
  await expect(field).toBeFocused();
  expect(await findInPage(page, "canary-refused")).toEqual([]);
  // Undo does not bring it back either.
  await page.keyboard.press("Meta+z");
  await expect(field).toHaveValue("");

  // The field is empty while the engine thinks, and stays so if it never
  // answers.
  await page.keyboard.type("canary-lost");
  const engine = (await ws.goober.enginePid()) as number;
  process.kill(engine, "SIGSTOP");
  await page.keyboard.press("Enter");
  await expect(row.getByRole("button", { name: "Save key" })).toHaveAttribute(
    "aria-disabled",
    "true",
  );
  await expect(field).toHaveValue("");
  expect(await findInPage(page, "canary-lost")).toEqual([]);
  process.kill(engine, "SIGKILL");
  await expect(row.getByRole("alert")).toContainText("connection was lost");
  expect(await findInPage(page, "canary-lost")).toEqual([]);
  await ws.goober.connected();

  await page.keyboard.type("canary-cancelled");
  await page.keyboard.press("Escape");
  await expect(field).toHaveCount(0);
  await expect(add).toBeFocused();
  expect(await findInPage(page, "canary-cancelled")).toEqual([]);

  await add.click();
  await page.keyboard.type("canary-accepted");
  await page.keyboard.press("Enter");
  await expect(row.getByRole("status")).toHaveText("In the Keychain");
  await expect(row.getByRole("button", { name: "Test" })).toBeFocused();
  expect(await findInPage(page, "canary-accepted")).toEqual([]);
  expect(await ws.call("secrets.exists", { provider: "anthropic" })).toEqual({
    exists: true,
  });
  expect(
    await page.evaluate(() => JSON.stringify([{ ...localStorage }])),
  ).not.toContain("canary");
  for (const canary of ["canary-refused", "canary-lost", "canary-accepted"])
    expect(await isInMemory(page, canary), canary).toBe(false);

  // Replacing starts with an empty field, and removing asks first.
  await row.getByRole("button", { name: "Replace" }).click();
  await expect(field).toHaveValue("");
  await row.getByRole("button", { name: "Cancel" }).click();
  await row.getByRole("button", { name: "Remove" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("The agents and what they said stay");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await dialog.getByRole("button", { name: "Remove key" }).click();
  await expect(row.getByRole("status")).toHaveText("Not added");
  await expect(add).toBeFocused();
  expect(await ws.call("secrets.exists", { provider: "anthropic" })).toEqual({
    exists: false,
  });
});

test("key_test: what the provider said is put into words", async ({ ws }) => {
  await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([
    { error: { code: "auth" } },
    { error: { code: "rate_limited" } },
    { text: ["Hi"] },
  ]);
  const { page } = ws;
  await ws.open("settings", "keys");
  const row = page.locator('[data-setting-id="keys.anthropic"]');
  const button = row.getByRole("button", { name: "Test" });
  await button.click();
  await expect(row.getByRole("alert")).toContainText("refused this key");
  await button.click();
  await expect(row.getByRole("alert")).toContainText("fewer requests");
  await button.click();
  await expect(row.getByRole("status")).toHaveText("It works");
  await expect(row.getByRole("alert")).toHaveCount(0);
  await expect(button).toBeFocused();
});

test("price_prompt: a model without a price asks for one", async ({ ws }) => {
  await ws.onboard();
  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "fireworks",
    model: UNKNOWN,
  });
  await ws.call("secrets.set", { provider: "fireworks", key: "x" });
  const { page } = ws;
  const model = { provider: "fireworks", model: UNKNOWN };

  // Where the engine can't go on without it.
  await ws.open("settings", "keys");
  const row = page.locator('[data-setting-id="keys.fireworks"]');
  await row.getByRole("button", { name: "Test" }).click();
  await expect(row).toContainText("doesn't know what this model costs");
  expect(await ws.requests()).toEqual([]);

  // And where the model is chosen.
  await ws.open("agents", agent.id);
  const goesIn = page.getByLabel("What goes in, dollars");
  const comesOut = page.getByLabel("What comes out, dollars");
  await expect(goesIn).toHaveValue("");
  await goesIn.fill("0.375");
  await page.getByRole("button", { name: "Save price" }).click();
  await expect(page.getByRole("alert")).toContainText("Enter both prices");
  expect((await ws.call("price.get", model)).rates).toBeNull();
  await comesOut.fill("1.1");
  await comesOut.press("Enter");
  await expect(
    page.getByText("You entered $0.375 reading and $1.10 writing"),
  ).toBeVisible();
  const { rates, entered } = await ws.call("price.get", model);
  expect(rates).toMatchObject({ input: 375_000, output: 1_100_000 });
  expect(entered).toBe(true);

  await ws.open("settings", "keys");
  await ws.script([{ text: ["Hi"] }], "fireworks");
  await row.getByRole("button", { name: "Test" }).click();
  await expect(row.getByRole("status")).toHaveText("It works");

  // It can be corrected, starting from what it is.
  await ws.open("agents", agent.id);
  await page.getByRole("button", { name: "Change price" }).click();
  await expect(goesIn).toHaveValue("0.375");
  await goesIn.fill("0.5");
  await goesIn.press("Enter");
  await expect(page.getByText("You entered $0.50 reading")).toBeVisible();
});

test("notifications_settings: each switch is a setting that stays", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  const names = {
    "notify.need": "A session needs you",
    "notify.done": "A coding agent finishes",
    "notify.limit": "A limit is reached",
    "notify.sound": "Play a sound",
  } as const;
  const keys = Object.keys(names) as (keyof typeof names)[];
  const before = await ws.call("settings.get", { keys });
  expect(before).toEqual({
    "notify.need": true,
    "notify.done": true,
    "notify.limit": true,
    "notify.sound": false,
  });
  await ws.open("settings", "notifications");
  for (const key of keys) {
    const box = page.getByRole("checkbox", { name: names[key] });
    await expect(box).toBeChecked({ checked: before[key] === true });
    await box.click();
    await expect(box).toBeChecked({ checked: before[key] !== true });
  }
  const turned = Object.fromEntries(keys.map((key) => [key, !before[key]]));
  await expect.poll(() => ws.call("settings.get", { keys })).toEqual(turned);

  await ws.restart();
  expect(await ws.call("settings.get", { keys })).toEqual(turned);
  await ws.open("settings", "notifications");
  for (const key of keys)
    await expect(
      ws.page.getByRole("checkbox", { name: names[key] }),
    ).toBeChecked({
      checked: turned[key] === true,
    });
});

test("tools: the tool for new builds, and a number in its range", async ({
  ws,
}) => {
  await new Installed(ws).install("codex");
  await ws.onboard();
  const { page } = ws;
  await ws.open("settings", "tools");
  await page.getByRole("radio", { name: "Codex" }).click();
  const warn = page.getByLabel("Warn me above this many running at once");
  await expect(warn).toHaveValue("6");
  for (const wrong of ["100", "0", "many", "2.5"]) {
    await warn.fill(wrong);
    await warn.press("Enter");
    await expect(page.getByRole("alert")).toContainText("Not saved");
    // It stays to be corrected, and Escape puts the old one back.
    await expect(warn).toHaveValue(wrong);
    await warn.press("Escape");
    await expect(warn).toHaveValue("6");
    await expect(page.getByRole("alert")).toHaveCount(0);
  }
  await warn.fill("12");
  await warn.press("Enter");
  const keys = ["tools.build_with", "tools.warn_above"];
  await expect
    .poll(() => ws.call("settings.get", { keys }))
    .toEqual({ "tools.build_with": "codex", "tools.warn_above": 12 });
});

test("profile: a text is saved when the user is done with it", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.open("settings", "you");
  const name = page.getByLabel("Name", { exact: true });
  const about = page.getByLabel("About you");
  const stored = () => ws.call("profile.get", {});

  await name.fill("  Robin ");
  expect((await stored()).name).toBeNull();
  await name.press("Enter");
  await expect(name).toHaveValue("Robin");
  expect((await stored()).name).toEqual({ text: "Robin" });

  // Enter belongs to a longer text. Going away from the field saves it.
  await about.fill("One\nTwo");
  await about.press("Enter");
  await about.pressSequentially("Three");
  await name.focus();
  await expect
    .poll(async () => (await stored()).about)
    .toEqual({ text: "One\nTwo\nThree" });

  // And so does going to another page, and quitting.
  await name.fill("Robin H");
  await page.getByRole("link", { name: "Coding tools" }).click();
  await expect
    .poll(async () => (await stored()).name)
    .toEqual({ text: "Robin H" });
  await ws.open("settings", "you");
  await name.fill("");
  await name.press("Enter");
  await expect.poll(async () => (await stored()).name).toBeNull();
  await name.fill("Robin again");
  await ws.goober.close();
  await expect
    .poll(async () => (await stored()).name)
    .toEqual({ text: "Robin again" });
});

const SECTIONS = ["you", "notifications", "keys", "limits", "tools"];

test("a11y: every section of the settings, with and without choices", async ({
  ws,
}) => {
  const { page } = ws;
  await ws.open("settings", "limits", "first", "agents");
  expect(await violations(page), "limits not chosen").toEqual([]);
  await expectReachable(page);
  await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  for (const section of SECTIONS) {
    await ws.open("settings", section);
    if (section === "keys")
      await expect(page.getByRole("button", { name: "Test" })).toBeVisible();
    // What can be done about a tool comes once Goober has looked for it.
    if (section === "tools")
      await expect(page.getByText("You don't have one yet")).toBeVisible();
    expect(await violations(page), section).toEqual([]);
    await expectReachable(page);
  }
  // With something wrong, and with a question open.
  await ws.open("settings", "keys");
  await page.getByRole("button", { name: "Add key for OpenAI" }).click();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toBeVisible();
  expect(await violations(page), "a refused key").toEqual([]);
  await page.getByRole("button", { name: "Remove key for Anthropic" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await violations(page), "a question").toEqual([]);
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("button", { name: "Remove key for Anthropic" }),
  ).toBeFocused();
  expect(await ws.call("secrets.exists", { provider: "anthropic" })).toEqual({
    exists: true,
  });
});

test("the menu of the app opens the settings, and leaves whoever is there already", async ({
  ws,
}) => {
  await ws.onboard();
  const { page } = ws;
  const choose = () =>
    ws.goober.app.evaluate(({ Menu }) => {
      const item = Menu.getApplicationMenu()?.getMenuItemById("settings");
      item?.click();
      return [item?.label, item?.accelerator];
    });
  expect(await choose()).toEqual(["Settings…", "Command+,"]);
  await expect(
    page.getByRole("heading", { name: "Your profile" }),
  ).toBeVisible();
  await ws.open("settings", "limits");
  await choose();
  await page.waitForTimeout(200);
  expect(await page.evaluate(() => location.hash)).toBe("#/settings/limits");
});
