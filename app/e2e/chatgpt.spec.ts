// A plan of ChatGPT's, as the user meets it: what they read before the sign-in,
// the wait for the browser, how it can end, and signing out again. What the page
// may never learn is in chatgpt-sign-in.spec.ts.
//
// The answers about the account come from plans.ts. No browser opens, and nothing
// reaches OpenAI.

import type { SignInState } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { NOBODY, Plans } from "./plans.ts";
import { Installed } from "./stand-ins.ts";
import {
  expect,
  expectReachable,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const main = (page: Page) => page.getByRole("main");
const heading = (page: Page) => page.locator("main h1");
const row = (page: Page) => page.locator('[data-place="chatgpt"]');
const button = (page: Page, name: string | RegExp) =>
  row(page).getByRole("button", { name });
const link = (page: Page, name: string | RegExp) =>
  row(page).getByRole("link", { name });

const TRAINING =
  "With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.";
const CREDITS =
  "Usage comes from your ChatGPT plan or credits. Credits can be used if your account has some.";
const SAM: Partial<SignInState> = {
  phase: "signed_in",
  account: "Sam Rivera",
};
/** A name that somebody wrote stands apart from the sentence around it. */
const SIGNED_IN = "Signed in as \u2068Sam Rivera\u2069.";

async function begin(ws: Workspace): Promise<Plans> {
  await new Installed(ws).shell("");
  return Plans.begin(ws.goober);
}

/** From the row to the wait for the browser. */
async function toBrowser(page: Page): Promise<void> {
  await button(page, "Continue with ChatGPT").click();
  await button(page, "Continue in the browser").click();
  await expect(row(page)).toContainText("Waiting for your answer");
}

test("chatgpt_first_run: what to know first, then the browser, then the limits", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  // The code comes before the models, and is there.
  await ws.project([]);
  await ws.open("home", "models");
  await expect(row(page)).toContainText(
    "Codex uses the same plan. Goober needs its own sign-in.",
  );
  await expect(row(page)).not.toContainText(TRAINING);
  await button(page, "Continue with ChatGPT").click();

  // Both sentences, and only then the button that opens the browser.
  await expect(row(page)).toContainText(TRAINING);
  await expect(row(page)).toContainText(CREDITS);
  await expect(link(page, "How to opt out")).toHaveAttribute(
    "href",
    "https://help.openai.com/en/articles/7730893-data-controls-in-chatgpt",
  );
  await expect(link(page, "Your usage at ChatGPT")).toHaveAttribute(
    "href",
    "https://chatgpt.com/settings/usage",
  );
  await expect(row(page).locator("img, .button svg")).toHaveCount(0);
  const open = button(page, "Continue in the browser");
  await expect(open).toBeFocused();
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Enter");
  await expect(row(page)).toContainText(
    "Waiting for your answer in the browser. This goes on by itself after that.",
  );
  await expect(button(page, "Cancel")).toBeFocused();
  expect(await violations(page)).toEqual([]);

  // The answer comes, and nobody has to press anything.
  await plans.chatgpt(SAM);
  await expect(heading(page)).toHaveText("Limits");
  await expect(main(page)).not.toContainText("$");
  await expect(main(page)).toContainText(
    "If your ChatGPT account has credits, OpenAI can use them once the plan is used up. Goober can't see that. These two limits are what stops it.",
  );
  // That is how it is with the other one.
  await expect(main(page)).not.toContainText(/usage credits|asks you/);
  await ws.open("home", "models");
  await expect(row(page)).toContainText(SIGNED_IN);
  // A key was asked for nowhere.
  expect(await plans.times("secrets.set")).toBe(0);
});

test("chatgpt_models: the list comes with the sign-in and the limits, and can stay away", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  await plans.chatgpt(SAM);
  await page.reload();
  await ws.open("agents", "new");
  const group = page.locator('.model-group[data-provider="chatgpt"]');
  const rows = group.getByRole("radio");
  const byId = page.getByRole("radio", { name: /^Another model/ });
  const id = page.getByLabel("The model's id");

  // Nobody is asked before the limits are chosen, and then it is there.
  await expect(group).toContainText(
    "The list of its models comes once your limits for plans are chosen.",
  );
  await expect(rows).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await group.getByRole("link", { name: "Choose limits" }).click();
  await page.getByRole("button", { name: "Use these limits" }).click();
  await expect(heading(page)).toHaveText("New agent");
  await expect(rows.first()).toBeChecked();
  await expect(group).not.toContainText("list of its models");
  // OpenAI says of none that it is the usual one, so Goober doesn't either.
  await expect(group).not.toContainText("Usually the right one");

  // Without it a model is entered by its id. The picker says why, and looks again.
  await plans.withoutList("chatgpt_unreachable");
  await page.reload();
  await expect(group).toContainText(
    "Goober couldn't reach ChatGPT, so the list of its models isn't here. You can enter a model by its id below.",
  );
  await expect(byId).toBeChecked();
  await expect(page.getByLabel("Where its model comes from")).toHaveValue(
    "chatgpt",
  );
  await expect(id).toHaveValue("");
  expect(await violations(page)).toEqual([]);
  const look = group.getByRole("button", { name: "Look again" });
  await look.click();
  await expect(look).toBeFocused();
  // It takes nothing while it looks.
  await expect(look).toBeEnabled();
  await plans.withoutList(undefined);
  await look.press("Enter");
  await expect(rows.first()).toBeChecked();
  await expect(rows.first()).toBeFocused();
  await expect(id).toHaveCount(0);
});

test("chatgpt_cancel: before the browser, and while it is open", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  await ws.open("home", "models");
  await button(page, "Continue with ChatGPT").click();
  await button(page, "Cancel").click();
  await expect(button(page, "Continue with ChatGPT")).toBeFocused();
  expect(await plans.times("chatgpt.sign_in_cancel")).toBe(0);

  await toBrowser(page);
  await plans.onCancel({ error: "chatgpt_cancelled" });
  await button(page, "Cancel").click();
  await expect(button(page, "Continue with ChatGPT")).toBeVisible();
  await expect(row(page).getByRole("alert")).toHaveCount(0);
});

test("chatgpt_messages: how a sign-in can end, in plain words", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  await ws.open("home", "models");
  const ends: [code: string, theirs: string | null, said: string][] = [
    ["chatgpt_denied", null, "You said no at ChatGPT, so nobody is signed in."],
    ["chatgpt_timed_out", null, "so Goober stopped waiting."],
    ["chatgpt_unreachable", null, "Goober couldn't reach OpenAI."],
    [
      "chatgpt_provider_error",
      "server_error",
      'OpenAI calls the reason "server_error".',
    ],
    // Whatever else comes there is no word for the user.
    [
      "chatgpt_provider_error",
      "<b>call 555</b>",
      'OpenAI calls the reason "unknown".',
    ],
    ["id_token_nonce", null, "Something in OpenAI's answer wasn't right"],
  ];
  await button(page, "Continue with ChatGPT").click();
  for (const [error, provider_code, said] of ends) {
    await plans.chatgpt(NOBODY);
    await button(page, "Continue in the browser").click();
    await expect(row(page)).toContainText("Waiting for your answer");
    await plans.chatgpt({ error, provider_code });
    await expect(row(page).locator(".problem, [role=alert]")).toContainText(
      said,
    );
    await expect(row(page)).not.toContainText("call 555");
  }
  expect(await violations(page)).toEqual([]);
});

test("chatgpt_settings_ui: who is signed in, in use or not, and signing out", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  await plans.use("chatgpt");
  await ws.open("settings", "keys");
  await expect(row(page)).toContainText(SIGNED_IN);
  await expect(row(page)).toContainText("In use");
  await expect(row(page)).toContainText(TRAINING);
  await expect(row(page)).toContainText(CREDITS);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  // Not using it keeps the account.
  await button(page, "Stop using it").click();
  await expect(button(page, "Use it")).toBeFocused();
  await expect(row(page)).toContainText(SIGNED_IN);
  await page.keyboard.press("Enter");
  await expect(row(page)).toContainText("In use");

  // The engine says what came of signing out, for as long as it is so.
  await plans.says("chatgpt.sign_out", {});
  const text = "You are signed out. The Keychain didn't let Goober delete it.";
  await plans.chatgpt({
    signed_out: { cleared: false, text } as SignInState["signed_out"],
  });
  await button(page, "Sign out").click();
  await expect(row(page)).toContainText(text);
  await expect(row(page)).not.toContainText("Sam Rivera");
  // It isn't all gone, so it can be tried again.
  await expect(button(page, "Sign out")).toBeVisible();
  await plans.chatgpt({
    signed_out: {
      cleared: true,
      text: "You are signed out.",
    } as SignInState["signed_out"],
  });
  await button(page, "Sign out").click();
  await expect(button(page, "Sign out")).toHaveCount(0);
  await expect(button(page, "Continue with ChatGPT")).toBeFocused();
});

test("chatgpt_settings_ui: whoever stopped using it and signed out can sign in again", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  await plans.use("chatgpt");
  await ws.open("settings", "keys");
  const key = "providers.chatgpt.enabled";
  const isOn = async () =>
    (await ws.call("settings.get", { keys: [key] }))[key];
  await button(page, "Stop using it").click();
  await expect.poll(isOn).toBe(false);
  await plans.says("chatgpt.sign_out", {});
  await plans.chatgpt(NOBODY);
  await button(page, "Sign out").click();
  // Reading about it turns nothing on.
  await button(page, "Continue with ChatGPT").click();
  await expect(row(page)).toContainText(TRAINING);
  expect(await isOn()).toBe(false);
  await button(page, "Continue in the browser").click();
  await expect(row(page)).toContainText("Waiting for your answer");
  expect(await isOn()).toBe(true);
  await plans.chatgpt(SAM);
  await expect(row(page)).toContainText("In use");
});

test("chatgpt_settings_ui: signing in again, and another attempt that comes to nothing", async ({
  ws,
}) => {
  const { page } = ws;
  const plans = await begin(ws);
  const again = "OpenAI ended the sign-in. Sign in with ChatGPT again.";
  await plans.chatgpt({
    account: "Sam Rivera",
    again: { reason: "lapsed", text: again },
  } as Partial<SignInState>);
  await ws.open("settings", "keys");
  await expect(row(page)).toContainText(again);
  await expect(button(page, "Sign out")).toBeVisible();
  await toBrowser(page);
  await plans.onCancel(SAM);
  await button(page, "Cancel").click();
  await expect(row(page)).toContainText(SIGNED_IN);
});

test("chatgpt_looks: small, light and with large text", async ({ ws }) => {
  test.slow();
  const { page } = ws;
  await begin(ws);
  for (const look of [
    { "look.palette": "paper" },
    { "look.palette": "high_contrast" },
    { "look.palette": "charcoal", "look.size": 22, "look.space": "roomy" },
  ] as const) {
    for (const [key, value] of Object.entries(look))
      await ws.call("settings.set", { key, value } as never);
    await expect(page.locator("html")).toHaveAttribute(
      "data-palette",
      look["look.palette"],
    );
    for (const [width, height] of [
      [1024, 700],
      [860, 600],
    ] as const) {
      await toSize(ws, width, height);
      await ws.open("home");
      await ws.open("home", "models");
      await button(page, "Continue with ChatGPT").click();
      await expect(button(page, "Continue in the browser")).toBeVisible();
      const where = `${width} ${JSON.stringify(look)}`;
      const wide = () =>
        page.evaluate(() => {
          const it = document.querySelector(".screen") as HTMLElement;
          return it.scrollWidth - it.clientWidth;
        });
      await expect.poll(wide, where).toBeLessThanOrEqual(0);
      expect(await violations(page), where).toEqual([]);
    }
  }
});
