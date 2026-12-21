import type { Outcome } from "@goober/protocol";
import { expect, test } from "vitest";
import { isSignInAddress, startSignIn } from "./sign-in.ts";

const TICKET = "a".repeat(64);
const CANARY_STATE = "canarystateqzxwvkjhgfdbcm";
const ADDRESS = `https://auth.openai.com/api/accounts/authorize?response_type=code&state=${CANARY_STATE}&nonce=n`;

function engine(answer: Outcome) {
  const asked: [string, object][] = [];
  return {
    asked,
    invoke: async (method: string, params: object) => {
      asked.push([method, params]);
      return method === "chatgpt.sign_in_start" ? answer : { result: {} };
    },
  };
}

test("chatgpt_url_main_only: the page is told waiting, never the address", async () => {
  const opened: string[] = [];
  const it = engine({ result: { address: ADDRESS } });
  const answer = await startSignIn(it, TICKET, (address) =>
    opened.push(address),
  );
  expect(answer).toEqual({ state: "waiting" });
  expect(JSON.stringify(answer)).not.toContain(CANARY_STATE);
  expect(opened).toEqual([ADDRESS]);
  expect(it.asked).toEqual([["chatgpt.sign_in_start", { ticket: TICKET }]]);
});

test("chatgpt_url_main_only: an address of another origin or path is not opened", async () => {
  const others = [
    "http://auth.openai.com/api/accounts/authorize?state=x",
    "https://auth.openai.com.evil.example/api/accounts/authorize?state=x",
    "https://evil.example/api/accounts/authorize?state=x",
    "https://user@auth.openai.com/api/accounts/authorize?state=x",
    "https://auth.openai.com:8443/api/accounts/authorize?state=x",
    "https://auth.openai.com/api/accounts/authorize/x?state=x",
    "https://auth.openai.com/api/accounts/x/../authorize?state=x",
    "https://auth.openai.com/api/accounts/authorize",
    "https://auth.openai.com/api/accounts/authorize?state=x#y",
    "HTTPS://AUTH.OPENAI.COM/api/accounts/authorize?state=x",
    "https://auth.openai.com\\@evil.example/api/accounts/authorize?state=x",
    "http://127.0.0.1:1455/goober-chatgpt-auth-stub/authorize?state=x",
    "javascript:alert(1)",
    "",
  ];
  for (const address of others) {
    expect(isSignInAddress(address), address).toBe(false);
    const opened: string[] = [];
    const it = engine({ result: { address } });
    const answer = await startSignIn(it, TICKET, (to) => opened.push(to));
    expect(answer, address).toEqual({ error: "chatgpt_address_refused" });
    expect(opened).toEqual([]);
    expect(it.asked.map(([method]) => method)).toEqual([
      "chatgpt.sign_in_start",
      "chatgpt.sign_in_cancel",
    ]);
  }
  expect(isSignInAddress(ADDRESS)).toBe(true);
});

test("a refusal gives its code, or unknown", async () => {
  const refused = engine({
    error: { code: "chatgpt_notice_not_shown", message: "show the notice" },
  });
  expect(await startSignIn(refused, TICKET, () => {})).toEqual({
    error: "chatgpt_notice_not_shown",
  });
  const odd = engine({ error: { code: "<b>x</b>", message: "" } });
  expect(await startSignIn(odd, TICKET, () => {})).toEqual({
    error: "unknown",
  });
});

test("a ticket has the form of one, or nothing is asked", async () => {
  for (const ticket of ["", "x", "A".repeat(64), 7, null, { ticket: TICKET }]) {
    const it = engine({ result: { address: ADDRESS } });
    expect(await startSignIn(it, ticket, () => {})).toEqual({
      error: "bad_request",
    });
    expect(it.asked).toEqual([]);
  }
});
