import type { Message, ReplyDocument } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine.
vi.stubGlobal("window", {
  goober: { onStatus() {}, onDelivery() {} },
  addEventListener() {},
});
vi.stubGlobal("localStorage", { length: 0, getItem: () => null });
const { EndNote, wroteBefore } = await import("./ends.tsx");

const doc = (title: string, version: number | null = 1): ReplyDocument => ({
  id: title,
  title: { text: title },
  version,
});

/** Without the marks that keep the direction of a title to itself. */
const plain = (text: string) => text.replace(/[\u2068\u2069]/g, "");

const said = (documents: ReplyDocument[] | undefined, state = "interrupted") =>
  plain(
    wroteBefore(
      { state, documents } as Pick<Message, "state" | "documents">,
      "Ana",
    ),
  );

test("a reply that ended early says which documents it had written", () => {
  expect(said([doc("The plan")])).toBe(
    ' Before that, Ana wrote in "The plan".',
  );
  expect(said([doc("A"), doc("B", 4), doc("C")])).toBe(
    ' Before that, Ana wrote in "A", "B", and "C".',
  );
  expect(said([doc("A", null)])).toBe(
    ' Before that, Ana suggested a change to "A".',
  );
  expect(said([doc("A", null), doc("B")])).toBe(
    ' Before that, Ana wrote in "B" and suggested a change to "A".',
  );
  const gone: ReplyDocument = { id: "x", title: "purged", version: 2 };
  expect(said([gone])).toBe(
    " Before that, Ana wrote in a document that you deleted.",
  );
});

test("nothing is said where there is nothing to say", () => {
  expect(said(undefined)).toBe("");
  expect(said([])).toBe("");
  // It is all there, and the agent has said what it did.
  expect(said([doc("A")], "complete")).toBe("");
});

/** What is under a reply that ended early for this reason. */
const ended = (code: string, documents: ReplyDocument[] = []) => {
  const message = {
    agent_id: null,
    state: "interrupted",
    end: { code, status: null, retry_at: null },
    short_reason: null,
    documents,
  } as unknown as Message;
  const note = (
    <EndNote message={message} name="Ana" some project="p" ask={undefined} />
  );
  return plain(renderToStaticMarkup(note));
};

test("it is part of what the end of a stopped reply says", () => {
  expect(ended("stopped", [doc("<b>The plan</b>")])).toContain(
    "You stopped this. Before that, Ana wrote in &quot;&lt;b&gt;The plan&lt;/b&gt;&quot;.",
  );
});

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
  const words = ended("context_full", [doc("A")]);
  expect(words).toContain(
    "is longer than Ana can read, so there is no answer.",
  );
  expect(words).not.toContain("sent");
});
