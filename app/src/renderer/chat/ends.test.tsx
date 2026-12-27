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

test("it is part of what the end of a stopped reply says", () => {
  const message = {
    agent_id: null,
    state: "interrupted",
    end: { code: "stopped", status: null, retry_at: null },
    short_reason: null,
    documents: [doc("<b>The plan</b>")],
  } as unknown as Message;
  const note = (
    <EndNote message={message} name="Ana" some project="p" ask={undefined} />
  );
  expect(plain(renderToStaticMarkup(note))).toContain(
    "You stopped this. Before that, Ana wrote in &quot;&lt;b&gt;The plan&lt;/b&gt;&quot;.",
  );
});
