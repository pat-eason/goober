// The sign-in with ChatGPT, as far as the page and the main process go. The
// browser is never opened: what would go to it is kept. Nothing reaches OpenAI,
// because each sign-in here is cancelled before any callback.

import type { IpcMainInvokeEvent } from "electron";
import { CHANNEL } from "../src/preload/api.ts";
import { filesWith, findInPage, isInMemory } from "./find.ts";
import { type Goober, TEST_ENGINE } from "./goober.ts";
import { Installed } from "./stand-ins.ts";
import { expect, test } from "./workspace.ts";

/** Nothing opens from now on. Resolves with what asks for what would have. */
async function keepOpened(goober: Goober): Promise<() => Promise<string[]>> {
  await goober.app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  return () =>
    goober.app.evaluate(
      () => (globalThis as unknown as { opened: string[] }).opened,
    );
}

/** What only the browser and the engine know of this attempt. */
function secretsOf(address: string | undefined): string[] {
  expect(address).toMatch(
    /^https:\/\/auth\.openai\.com\/api\/accounts\/authorize\?/,
  );
  const query = new URL(address as string).searchParams;
  const secrets = ["state", "nonce", "ext_agent_host_id", "code_challenge"].map(
    (name) => query.get(name) as string,
  );
  for (const value of secrets) expect(value.length).toBeGreaterThan(30);
  return secrets;
}

test("chatgpt_url_main_only: the page never gets the address or its values", async ({
  goober,
}) => {
  const page = await goober.launch({ engine: TEST_ENGINE });
  await goober.connected();
  const opened = await keepOpened(goober);
  // Everything that the page is given, kept to be searched afterwards.
  const told: unknown[] = [];
  const ask = async (method: string, params: object) => {
    const answer = await page.evaluate(
      ([method, params]) =>
        window.goober.invoke(method as never, params as object),
      [method, params] as const,
    );
    told.push(answer);
    return answer as {
      result?: Record<string, unknown>;
      error?: { code: string };
    };
  };

  const notice = await ask("chatgpt.sign_in_notice", {});
  const ticket = notice.result?.ticket as string;
  expect(ticket).toMatch(/^[0-9a-f]{64}$/);

  // The page may not call the method that answers with the address.
  expect(await ask("chatgpt.sign_in_start", { ticket })).toMatchObject({
    error: { code: "bad_request" },
  });
  // Without a click, nothing opens.
  const signIn = () =>
    page.evaluate((ticket) => window.goober.chatgptSignIn(ticket), ticket);
  const unclicked = await signIn();
  told.push(unclicked);
  expect(unclicked).toEqual({ error: "no_click" });
  expect(await opened()).toEqual([]);

  // After a click, main opens OpenAI's sign-in page and tells the page only
  // that it waits.
  await page.mouse.click(5, 5);
  const answer = await signIn();
  told.push(answer);
  expect(answer).toEqual({ state: "waiting" });
  const [address, ...more] = await opened();
  expect(more).toEqual([]);
  const secrets = secretsOf(address);

  told.push(await ask("chatgpt.sign_in_state", {}));
  expect(told.at(-1)).toMatchObject({ result: { phase: "waiting" } });
  told.push(await ask("chatgpt.sign_in_cancel", {}));
  await expect
    .poll(async () => (await ask("chatgpt.sign_in_state", {})).result)
    .toMatchObject({ phase: "signed_out", error: "chatgpt_cancelled" });

  // None of it in what the page was told, its address, its document or its
  // storage.
  const seen = await page.evaluate(() =>
    JSON.stringify([
      location.href,
      document.documentElement.outerHTML,
      window.statuses ?? null,
      Object.entries(localStorage),
      Object.entries(sessionStorage),
    ]),
  );
  const text = JSON.stringify(told) + seen;
  for (const value of secrets) expect(text).not.toContain(value);
});

test("chatgpt_ui_no_secret: with the screen itself, in no memory, log or file", async ({
  ws,
}) => {
  const { page, goober } = ws;
  await new Installed(ws).shell("");
  const logged: string[] = [];
  page.on("console", (line) => logged.push(line.text()));
  // The engine has no list of these models yet, so nothing would offer the plan.
  await goober.app.evaluate(({ ipcMain }, channel) => {
    type Handler = (
      event: IpcMainInvokeEvent,
      method: string,
      params?: Record<string, unknown>,
    ) => unknown;
    const { _invokeHandlers: all } = ipcMain as unknown as {
      _invokeHandlers: Map<string, Handler>;
    };
    const real = all.get(channel) as Handler;
    all.set(channel, (event, method, params) =>
      real(
        event,
        method,
        params?.["provider"] === "chatgpt" ? { provider: "openai" } : params,
      ),
    );
  }, CHANNEL.invoke);
  const opened = await keepOpened(goober);
  await page.reload();
  await ws.open("settings", "keys");
  const row = page.locator('[data-place="chatgpt"]');
  await row.getByRole("button", { name: "Continue with ChatGPT" }).click();
  await row.getByRole("button", { name: "Continue in the browser" }).click();
  await expect(row).toContainText("Waiting for your answer in the browser");
  const [address, ...more] = await opened();
  expect(more).toEqual([]);
  const secrets = [address as string, ...secretsOf(address)];

  // So that finding nothing says something.
  await page.evaluate(() => {
    Object.assign(window, { control: ["canary", "control"].join("-") });
  });
  expect(await isInMemory(page, "canary-control")).toBe(true);
  expect(await findInPage(page, "canary-control")).not.toEqual([]);
  const nowhere = async () => {
    for (const value of secrets) {
      expect(await findInPage(page, value)).toEqual([]);
      expect(await isInMemory(page, value)).toBe(false);
      expect(await filesWith(goober.dir, value)).toEqual([]);
      expect(logged.join("\n")).not.toContain(value);
    }
  };
  await nowhere();
  await row.getByRole("button", { name: "Cancel" }).click();
  await expect(
    row.getByRole("button", { name: "Continue with ChatGPT" }),
  ).toBeVisible();
  await nowhere();
});
