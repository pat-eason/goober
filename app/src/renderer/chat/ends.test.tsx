import type { Message } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine.
vi.stubGlobal("window", {
  goober: { onStatus() {}, onDelivery() {} },
  addEventListener() {},
});
vi.stubGlobal("localStorage", { length: 0, getItem: () => null });
const { EndNote } = await import("./ends.tsx");

/** Without the marks that keep the direction of a title to itself. */
const plain = (text: string) => text.replace(/[\u2068\u2069]/g, "");

/** What is under a reply that ended early for this reason. */
const ended = (code: string) => {
  const message = {
    agent_id: null,
    state: "interrupted",
    end: { code, status: null, retry_at: null },
    short_reason: null,
  } as unknown as Message;
  const note = (
    <EndNote message={message} name="Ana" some project="p" ask={undefined} />
  );
  return plain(renderToStaticMarkup(note));
};

test("what OpenAI broke off is said once, and not twice", () => {
  expect(ended("chatgpt_failed")).toContain(">OpenAI broke this reply off.<");
  expect(ended("chatgpt_incomplete")).toContain(
    ">OpenAI ended this reply early.<",
  );
  // With the others it was somebody else, and that is said first.
  expect(ended("chatgpt_signed_out")).toContain(
    ">The reply broke off. You aren&#x27;t signed in with ChatGPT.",
  );
});

// The provider can have said it, and there can have been requests before it.
test("a conversation that is too long is not one that was never sent", () => {
  const words = ended("context_full");
  expect(words).toContain(
    "is longer than Ana can read, so there is no answer.",
  );
  expect(words).not.toContain("sent");
});
