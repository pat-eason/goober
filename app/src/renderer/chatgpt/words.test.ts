import { readFile } from "node:fs/promises";
import { join } from "node:path";
import type { SignInState } from "@goober/protocol";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { howItEnded, whyNot } = await import("./words.ts");
const { explainCode } = await import("../nav/data/problems.ts");

const documented = async (): Promise<Map<string, string>> => {
  const path = join(import.meta.dirname, "../../../../docs/CHATGPT.md");
  const rows = (await readFile(path, "utf8")).matchAll(
    /^\| `(chatgpt_[a-z_]+)` \| (.+) \|$/gm,
  );
  return new Map([...rows].map(([, code = "", text = ""]) => [code, text]));
};

test("chatgpt_messages: an agent that can't go on says what the document says", async () => {
  const rows = await documented();
  expect(rows.size).toBe(5);
  for (const [code, text] of rows) expect(explainCode(code), code).toBe(text);
});

test("chatgpt_messages: a reason of OpenAI's is shown only when it is a plain code", () => {
  expect(whyNot("chatgpt_token_refused", "invalid_grant")).toContain(
    '"invalid_grant"',
  );
  for (const theirs of [
    "",
    "a".repeat(65),
    "Invalid_Grant",
    "go to https://example.com",
    "<b>x</b>",
    "a\nb",
    "a\u202eb",
  ]) {
    const said = whyNot("chatgpt_token_refused", theirs);
    expect(said).toContain('"unknown"');
    if (theirs !== "") expect(said).not.toContain(theirs);
  }
  expect(whyNot("chatgpt_token_refused", "a".repeat(64))).not.toContain(
    "unknown",
  );
});

test("chatgpt_messages: every way that a sign-in can fail says that nobody is signed in, or what to do", () => {
  // One that the app has no words for is no code on the screen.
  const said = whyNot("chatgpt_something_new");
  expect(said).toContain("nobody is signed in");
  expect(said).not.toContain("chatgpt_");
  expect(whyNot("id_token_audience")).toBe(said);
});

test("chatgpt_messages: whoever has pressed Cancel is told nothing", () => {
  const ended = (error: string | null) =>
    howItEnded({ error, provider_code: null } as SignInState);
  expect(ended(null)).toBeUndefined();
  expect(ended("chatgpt_cancelled")).toBeUndefined();
  expect(ended("chatgpt_denied")).toContain("You said no");
});
