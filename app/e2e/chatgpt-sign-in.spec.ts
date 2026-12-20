// The sign-in with ChatGPT, as far as the page and the main process go. The
// browser is never opened: what would go to it is kept. Nothing reaches OpenAI,
// because each sign-in here is cancelled before any callback.

import { expect, TEST_ENGINE, test } from "./goober.ts";

test("chatgpt_url_main_only: the page never gets the address or its values", async ({
  goober,
}) => {
  const page = await goober.launch({ engine: TEST_ENGINE });
  await goober.connected();
  await goober.app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  const opened = () =>
    goober.app.evaluate(
      () => (globalThis as unknown as { opened: string[] }).opened,
    );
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
  expect(address).toMatch(
    /^https:\/\/auth\.openai\.com\/api\/accounts\/authorize\?/,
  );
  const query = new URL(address as string).searchParams;
  const secrets = ["state", "nonce", "ext_agent_host_id", "code_challenge"].map(
    (name) => query.get(name) as string,
  );
  for (const value of secrets) expect(value.length).toBeGreaterThan(30);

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
