import type { Page } from "@playwright/test";
import { StubProxy } from "./litellm.ts";
import {
  test as base,
  expect,
  expectReachable,
  violations,
  type Workspace,
} from "./workspace.ts";

/** Playwright has something called `proxy` itself. */
const test = base.extend<{ litellm: StubProxy; other: StubProxy }>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads the names.
  litellm: async ({}, use) => {
    const proxy = await StubProxy.start();
    await use(proxy);
    proxy.stop();
  },
  // biome-ignore lint/correctness/noEmptyPattern: Playwright reads the names.
  other: async ({}, use) => {
    const proxy = await StubProxy.start();
    await use(proxy);
    proxy.stop();
  },
});

const KEY = "canary-key-for-a-proxy";
const MODEL = "coder-large";

const heading = (page: Page) => page.locator("main h1");
const address = (page: Page) => page.getByLabel("Address", { exact: true });
const keyField = (page: Page) =>
  page.getByLabel("Key for this address", { exact: true });
const save = (page: Page) =>
  page.getByRole("button", { name: "Save the address and key" });
const modelBox = (page: Page, model: string) =>
  page.getByRole("checkbox", { name: new RegExp(`^${model}`) });
const rowOf = (page: Page, model: string) =>
  page.locator(".models .row").filter({ has: modelBox(page, model) });

/** Send what is written, and wait until the engine has it. */
async function enter(page: Page): Promise<void> {
  await page.keyboard.press("Enter");
  await expect(page.locator("[data-unsent]")).toHaveCount(0);
}

/** Set up as a user would leave it, with one model that has a price. */
async function setUp(ws: Workspace, proxy: StubProxy): Promise<void> {
  await ws.call("litellm.set", { address: proxy.address, key: KEY });
  await ws.call("litellm.set_models", { models: [MODEL] });
  await ws.call("price.set", {
    provider: "litellm",
    model: MODEL,
    input: 400_000,
    output: 1_600_000,
  });
}

/** An agent whose model comes from there, beside Margo, in a session. */
async function withFinch(ws: Workspace) {
  const { margo } = await ws.onboard();
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const { agent } = await ws.call("agent.create", {
    handle: "finch",
    name: "Finch",
    provider: "litellm",
    model: MODEL,
  });
  const { project } = await ws.project([margo, agent.id]);
  const { id: session } = await ws.call("session.create", {
    project_id: project,
    title: "Payment step",
  });
  return { margo, finch: agent.id, session };
}

test("litellm_setup_left: a model from there counts as soon as it is chosen", async ({
  ws,
  litellm: proxy,
}) => {
  proxy.key = KEY;
  const { page } = ws;
  await ws.open("settings", "keys", "litellm", "home");
  const done = (steps: number) =>
    page.getByRole("link", { name: `Back to Home, ${steps} of 4 done` });
  await expect(done(0)).toBeVisible();
  await address(page).fill(proxy.address);
  await keyField(page).fill(KEY);
  await save(page).click();
  // Nothing is asked before the limits, and two amounts are there to begin with.
  const look = page.getByRole("button", { name: "Test LiteLLM" });
  await look.click();
  await expect(heading(page)).toHaveText("Limits");
  expect(proxy.connections).toBe(0);
  await page.getByRole("button", { name: "Use these limits" }).click();
  await expect(heading(page)).toHaveText("LiteLLM");
  await expect(done(1)).toBeVisible();
  await look.click();
  // It can be asked now, but there is nothing to ask it for.
  await rowOf(page, MODEL)
    .getByRole("button", { name: `Enter a price for ${MODEL}` })
    .click();
  await expect(done(1)).toBeVisible();
  await page.getByLabel("Reading, $ per million tokens").fill("0.40");
  await page.getByLabel("Writing, $ per million tokens").fill("1.60");
  await page.getByRole("button", { name: "Save price" }).click();
  await expect(modelBox(page, MODEL)).toBeChecked();
  await expect(done(2)).toBeVisible();
});

test("litellm_settings_ui: from nothing to a model that agents can use", async ({
  ws,
  litellm: proxy,
}) => {
  proxy.key = KEY;
  await ws.onboard();
  const { page } = ws;
  await ws.open("settings", "keys");
  await expect(heading(page)).toHaveText("Models and keys");
  const place = page.locator('[data-place="litellm"]');
  await expect(place).toContainText("A proxy of your own.");
  await place.getByRole("button", { name: "Set it up" }).click();
  await expect(heading(page)).toHaveText("LiteLLM");
  await expect(heading(page)).toBeFocused();

  // No field for a key before there is an address, and then all of that is shown.
  await expect(address(page)).toHaveValue("");
  await expect(keyField(page)).toHaveCount(0);
  await address(page).fill(`HTTP://${proxy.short}/v1/`);
  await expect(page.getByText(`Goober uses ${proxy.address}.`)).toBeVisible();
  await expect(
    page.getByText(
      "Any program on this Mac that answers at this address gets your key and messages.",
    ),
  ).toBeVisible();
  await expect(
    page.getByText(
      `What an agent reads goes to ${proxy.short}, and from there to whichever company LiteLLM asks.`,
    ),
  ).toBeVisible();
  await expect(keyField(page)).toHaveAttribute("type", "password");

  // A key that can't be one is refused, and the field forgets it.
  await keyField(page).fill("two words");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("paste the key once");
  await expect(keyField(page)).toHaveValue("");
  await expect(keyField(page)).toBeFocused();
  expect(await ws.call("litellm.get", {})).toEqual({ place: null, key: null });
  expect(proxy.connections).toBe(0);

  await keyField(page).fill(KEY);
  await save(page).click();
  await expect(
    page.getByText("In the Keychain, for this address"),
  ).toBeVisible();
  await expect(address(page)).toHaveValue(proxy.address);
  await expect(address(page)).toBeFocused();
  await expect(keyField(page)).toHaveCount(0);
  // It is nowhere in the page, and it has not been sent by being saved.
  expect(await page.content()).not.toContain(KEY);
  expect(proxy.connections).toBe(0);

  await page.getByRole("button", { name: "Test LiteLLM" }).click();
  await expect(page.getByText("It works, 3 models there")).toBeVisible();
  expect(proxy.asked).toEqual([{ path: "/v1/models", key: KEY, body: {} }]);

  // What it has is offered and not chosen. Without a price it waits for one.
  const large = modelBox(page, MODEL);
  await expect(large).not.toBeChecked();
  await expect(rowOf(page, MODEL)).toContainText(
    "No price, so it can't be used while a spending limit is on",
  );
  await rowOf(page, MODEL)
    .getByRole("button", { name: `Enter a price for ${MODEL}` })
    .click();
  await page.getByLabel("Reading, $ per million tokens").fill("0.40");
  await page.getByLabel("Writing, $ per million tokens").fill("x");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("alert")).toContainText("Enter both prices");
  await page.getByLabel("Writing, $ per million tokens").fill("1.60");
  await page.getByRole("button", { name: "Save price" }).click();
  await expect(large).toBeChecked();
  await expect(rowOf(page, MODEL)).toContainText("Ready to use");
  await expect(rowOf(page, MODEL)).toContainText(
    "$0.40 reading, $1.60 writing",
  );
  expect(
    await ws.call("price.get", { provider: "litellm", model: MODEL }),
  ).toMatchObject({ rates: { input: 400_000, output: 1_600_000 } });

  // By its name, and off again. The row stays where it is.
  const add = page.getByLabel("Add a model by name");
  await add.fill("two words");
  await add.press("Enter");
  await expect(page.getByRole("alert")).toContainText("own id of the model");
  await add.fill("by-hand");
  await add.press("Enter");
  await expect(modelBox(page, "by-hand")).toBeChecked();
  await expect(add).toHaveValue("");
  const chosen = async () =>
    (await ws.call("settings.get", { keys: ["litellm.models"] }))[
      "litellm.models"
    ];
  expect(await chosen()).toEqual([MODEL, "by-hand"]);
  await modelBox(page, "by-hand").click();
  await expect(modelBox(page, "by-hand")).not.toBeChecked();
  expect(await chosen()).toEqual([MODEL]);
  await expect(
    page.getByText("Goober can't check what it reports"),
  ).toBeVisible();

  // A price that was entered somewhere else shows up as well.
  await ws.call("price.set", {
    provider: "litellm",
    model: "writer-small",
    input: 100_000,
    output: 200_000,
  });
  await expect(rowOf(page, "writer-small")).toContainText(
    "$0.10 reading, $0.20 writing",
  );

  // Back in the list it says so.
  await page
    .getByRole("navigation", { name: "Sections of the settings" })
    .getByRole("link", { name: "Models and keys" })
    .click();
  await expect(page.getByText(`Set up at ${proxy.short}.`)).toBeVisible();
  await expect(page.getByText("1 model", { exact: true })).toBeVisible();
});

test("litellm_new_address: the old key is not sent there, and nothing goes before the user has decided", async ({
  ws,
  litellm: proxy,
  other,
}) => {
  await ws.onboard();
  await setUp(ws, proxy);
  const { page } = ws;
  await ws.open("settings", "keys", "litellm.address");
  await expect(address(page)).toBeFocused();
  await expect(address(page)).toHaveValue(proxy.address);

  // An address that is not safe. Nothing changes.
  await address(page).fill("http://models.example.com");
  const problem = page.getByRole("alert");
  await expect(problem).toHaveText(
    "http works only for an address on this Mac. For any other, use https.",
  );
  await expect(address(page)).toHaveAttribute("aria-invalid", "true");
  await expect(
    page.getByText(
      `Nothing is saved or sent yet. Goober still uses ${proxy.short}.`,
    ),
  ).toBeVisible();
  await expect(keyField(page)).toHaveCount(0);
  await expect(page.locator(".models")).toHaveCount(0);

  // What was typed for one address is gone with it.
  await address(page).fill("https://models.example.com");
  await expect(
    page.getByText("Not on this Mac. The connection is encrypted."),
  ).toBeVisible();
  const why = page.getByText(/^This is a new address/);
  await expect(why).toContainText(
    `The key for ${proxy.short} was not sent here`,
  );
  await expect(why).toContainText(
    "The models you chose and their prices stay as they are",
  );
  await keyField(page).fill("typed-for-example");
  await address(page).fill(other.address);
  await expect(page.getByText(`goes to ${other.short},`)).toBeVisible();
  await expect(keyField(page)).toHaveValue("");

  // Second thoughts.
  await page.getByRole("button", { name: `Go back to ${proxy.short}` }).click();
  await expect(address(page)).toHaveValue(proxy.address);
  await expect(address(page)).toBeFocused();
  await expect(modelBox(page, MODEL)).toBeChecked();
  await address(page).fill("file:///etc/hosts");
  await expect(problem).toContainText("Start the address with http://");
  await address(page).press("Escape");
  await expect(problem).toHaveCount(0);
  await expect(address(page)).toHaveValue(proxy.address);
  expect(other.connections + proxy.connections).toBe(0);

  await address(page).fill(other.address);
  await page.getByRole("button", { name: "It needs no key" }).click();
  await expect(page.getByText("You said that it needs none")).toBeVisible();
  await page.getByRole("button", { name: "Test LiteLLM" }).click();
  await expect(page.getByText("It works, 3 models there")).toBeVisible();
  expect(other.asked.map(({ key }) => key)).toEqual([undefined]);
  expect(proxy.connections).toBe(0);

  // Going back to the first one asks for its key again.
  await address(page).fill(proxy.address);
  await expect(keyField(page)).toBeVisible();
  await page.keyboard.press("Escape");

  // And an end to all of it.
  await page.getByRole("button", { name: "Stop using LiteLLM" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText(`Goober forgets ${other.short}`);
  await dialog.getByRole("button", { name: "Stop using it" }).click();
  await expect(address(page)).toHaveValue("");
  await expect(address(page)).toBeFocused();
  expect(await ws.call("litellm.get", {})).toEqual({ place: null, key: null });
});

test("litellm_trouble: each kind says what can be done", async ({
  ws,
  litellm: proxy,
}) => {
  proxy.key = "another-key";
  const { session } = await withFinch(ws);
  const { page } = ws;
  await ws.open("settings", "keys", "litellm");
  await ws.call("litellm.set", { address: proxy.address, key: KEY });
  const row = page.locator('[data-setting-id="litellm.auth"]');
  const test = page.getByRole("button", { name: "Test LiteLLM" });
  await test.click();
  await expect(row.getByRole("alert")).toContainText("refused this key");
  await page.getByRole("button", { name: "Replace the key" }).click();
  await expect(keyField(page)).toBeFocused();
  await keyField(page).fill("another-key");
  await page.getByRole("button", { name: "Save key" }).click();
  await expect(test).toBeFocused();
  await test.press("Enter");
  await expect(row.getByRole("status")).toHaveText("It works, 3 models there");

  // In a conversation each question leads to the place where it is answered.
  await ws.open("projects", "session", session);
  const field = page.getByRole("textbox", { name: /^Message/ });
  const question = page.locator('[data-bar="question"]');
  await field.fill("@finch hello");
  await page.keyboard.press("Enter");
  await expect(question).toContainText("can't use its model");
  await ws.call("litellm.set_models", { models: [MODEL] });
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(question).toContainText("Goober doesn't know what");
  await expect(question).toContainText("Enter what you pay for the model");
  const before = proxy.asked.length;
  await ws.call("litellm.remove", {});
  await question.getByRole("button", { name: "Try again" }).click();
  await expect(question).toContainText("has nowhere to ask");
  expect(proxy.asked.length).toBe(before);
  await question.getByRole("link", { name: "Open LiteLLM" }).click();
  await expect(heading(page)).toHaveText("LiteLLM");

  // Nobody is there.
  await setUp(ws, proxy);
  proxy.stop();
  await page.goBack();
  await question.getByRole("button", { name: "Try again" }).click();
  const end = page.locator(".end").last();
  await expect(end).toContainText("couldn't reach your LiteLLM");
  await expect(end.getByRole("link", { name: "Open LiteLLM" })).toBeVisible();
});

test("litellm_notice: where the text goes is said before it goes", async ({
  ws,
  litellm: proxy,
}) => {
  const { session } = await withFinch(ws);
  await setUp(ws, proxy);
  const { page } = ws;
  await ws.open("projects", "session", session);
  const field = page.getByRole("textbox", { name: /^Message/ });
  const notice = page.locator('[data-bar="provider"]');
  await ws.script([{ text: ["Hello"] }]);
  await field.fill("Something only Margo has read");
  await enter(page);
  await ws.quiet(session);
  await field.fill("And you, @finch?");
  await expect(notice).toContainText(
    `answers through LiteLLM at ${proxy.short}. Everything said here so far goes there too, and from LiteLLM to whichever company it asks.`,
  );
  expect(proxy.connections).toBe(0);
  await enter(page);
  await ws.quiet(session);
  const [asked] = proxy.asked;
  expect(asked).toMatchObject({ path: "/v1/chat/completions", key: KEY });
  expect(asked?.body.model).toBe(MODEL);
  expect(JSON.stringify(asked?.body)).toContain("only Margo has read");
});

test("litellm_agent: its model is one of those that are used", async ({
  ws,
  litellm: proxy,
}) => {
  const { finch, margo } = await withFinch(ws);
  await setUp(ws, proxy);
  await ws.call("litellm.set_models", { models: [MODEL, "writer-small"] });
  const { page } = ws;
  await ws.open("agents", finch);
  /** What is there from the proxy, in the list of models. */
  const theirs = page.locator('.model-group[data-provider="litellm"]');
  const model = (name: string) => theirs.getByRole("radio", { name });
  const card = page.locator("[data-model]");
  const change = page.getByRole("button", { name: "Change model" });
  await expect(card).toContainText(MODEL);
  await expect(card).toContainText(`from LiteLLM at ${proxy.short}`);
  const pays = page.getByRole("region", { name: /How .*Finch.* pays/ });
  await expect(pays).toContainText(`Through LiteLLM at ${proxy.short}`);
  await expect(pays).toContainText(
    "$0.40 reading and $1.60 writing per million tokens, the prices you entered. Counted toward your limits.",
  );
  await change.click();
  await expect(theirs.locator("legend")).toHaveText(
    `Your LiteLLM Through your proxy at ${proxy.short}.`,
  );
  await expect(model(MODEL)).toBeChecked();
  await model("writer-small").check();
  await page.getByRole("button", { name: "Use writer-small" }).click();
  await expect(pays).toContainText("It has no price");
  await ws.call("litellm.set_models", { models: [MODEL] });
  await expect(pays).toContainText("isn't one of those you use");
  // It is still what this agent has, so it is still in the list.
  await change.click();
  await expect(model("writer-small")).toBeChecked();
  await expect(theirs.getByRole("radio")).toHaveCount(2);
  await expect(
    pays.getByRole("link", { name: "Open LiteLLM" }),
  ).toHaveAttribute("href", "#/settings/keys/litellm");

  // Another agent moves there once a model is picked, and not before.
  await ws.open("agents", margo);
  await change.click();
  const stored = async () => {
    const { agent } = await ws.call("agent.get", { id: margo });
    return [agent.provider, agent.model];
  };
  await model(MODEL).check();
  expect((await stored())[0]).toBe("anthropic");
  await page.getByRole("button", { name: `Use ${MODEL}` }).click();
  await expect.poll(stored).toEqual(["litellm", MODEL]);

  // And a new one, where there is nothing else. Goober doesn't know which of these
  // is the right one, so it says that one is missing.
  await ws.call("secrets.delete", { provider: "anthropic" });
  await ws.call("litellm.set_models", { models: [MODEL, "writer-small"] });
  await ws.open("agents", "new");
  await page.getByLabel("Name", { exact: true }).fill("Wren");
  const add = page.getByRole("button", { name: /^Add .*Wren/ });
  await expect(theirs.getByRole("radio", { checked: true })).toHaveCount(0);
  await add.click();
  await expect(theirs.getByRole("alert")).toBeVisible();
  await model(MODEL).check();
  await add.click();
  await expect(heading(page)).toHaveText("Wren");
});

test("litellm_untrusted_response: names and replies are text, whatever is in them", async ({
  ws,
  litellm: proxy,
}) => {
  const { session } = await withFinch(ws);
  await setUp(ws, proxy);
  const bad = [
    "<img src=x onerror=document.title='gone'>",
    "esc\u001b[31m",
    "rtl\u202egpj",
    "zero\u200bwidth",
  ];
  proxy.models = [...bad, "writer-small"];
  const { page } = ws;
  await ws.open("settings", "keys", "litellm");
  await page.getByRole("button", { name: "Ask LiteLLM for its list" }).click();
  await expect(modelBox(page, "writer-small")).toBeVisible();
  await expect(page.locator(".models .row")).toHaveCount(2);
  await expect(page.getByText("LiteLLM has 4 more")).toBeVisible();
  for (const name of bad)
    expect(await page.locator("main").innerText()).not.toContain(name);

  proxy.says.push(
    "<script>document.title='gone'</script> <b>bold</b> \u001b[31mred \u202egpj.exe",
  );
  await ws.open("projects", "session", session);
  await page.getByRole("textbox", { name: /^Message/ }).fill("@finch hello");
  await enter(page);
  await ws.quiet(session);
  const reply = page.locator("[data-message]").last();
  await expect(reply).toContainText("<b>bold</b>");
  await expect(reply).toContainText("U+202E");
  await expect(reply.locator("b, script, img")).toHaveCount(0);
  expect(await page.title()).not.toContain("gone");
});

test("litellm_many_models: a long list does not bury those that are used", async ({
  ws,
  litellm: proxy,
}) => {
  await ws.onboard();
  await setUp(ws, proxy);
  proxy.models = Array.from({ length: 1_200 }, (_, at) => `model-${at}`);
  const { page } = ws;
  await ws.open("settings", "keys", "litellm");
  await page.getByRole("button", { name: "Ask LiteLLM for its list" }).click();
  await expect(page.getByText("It works, 1000 models there")).toBeVisible();
  await expect(page.getByText("LiteLLM has 200 more")).toBeVisible();
  const rows = page.locator(".models .row");
  await expect(rows).toHaveCount(50);
  await expect(modelBox(page, MODEL)).toBeChecked();
  // One that is added does not end up behind those that are not shown.
  await page.getByLabel("Add a model by name").fill("by-hand");
  await page.keyboard.press("Enter");
  await expect(modelBox(page, "by-hand")).toBeChecked();
  await page.getByRole("button", { name: "Show 952 more" }).click();
  await expect(rows).toHaveCount(1_002);
});

test("a11y: the page about LiteLLM, in each of its states and sizes", async ({
  ws,
  litellm: proxy,
}) => {
  await ws.onboard();
  const { page } = ws;
  await ws.open("settings", "keys", "litellm");
  const look = async (state: string) => {
    for (const [width, height, scale] of [
      [1440, 900, 1],
      [480, 600, 1],
      [720, 450, 2],
    ] as const) {
      await page.setViewportSize({ width, height });
      await page.evaluate((scale) => {
        const { style } = document.documentElement;
        style.setProperty("--text-scale", String(scale));
      }, scale);
      const where = `${state}, ${width} x${scale}`;
      expect(await violations(page), where).toEqual([]);
      const wide = await page.evaluate(() =>
        [...document.querySelectorAll("html, .screen")]
          .filter((each) => each.scrollWidth > each.clientWidth)
          .map((each) => `${each.className} ${each.scrollWidth}`),
      );
      expect(wide, where).toEqual([]);
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.evaluate(() =>
      document.documentElement.style.removeProperty("--text-scale"),
    );
    await expectReachable(page);
  };
  await look("nothing yet");
  await address(page).fill("http://models.example.com");
  await expect(page.getByRole("alert")).toBeVisible();
  await look("not safe");
  await address(page).fill("https://models.example.com");
  await expect(keyField(page)).toBeVisible();
  await look("a new address");
  await setUp(ws, proxy);
  await page.keyboard.press("Escape");
  await address(page).press("Escape");
  await page.getByRole("button", { name: "Ask LiteLLM for its list" }).click();
  await page
    .getByRole("button", { name: "Enter a price for writer-small" })
    .click();
  await look("in use");
});
