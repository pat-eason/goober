import type { Message, ReplyDocument } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine.
vi.stubGlobal("window", {
  goober: { onStatus() {}, onDelivery() {} },
  addEventListener() {},
});
vi.stubGlobal("localStorage", { length: 0, getItem: () => null });
const { WroteLine } = await import("./wrote.tsx");

const doc = (title: string, version: number | null = 1): ReplyDocument => ({
  id: title,
  title: { text: title },
  version,
});

/** What is under a message, line by line, without the marks around a name. */
const lines = (documents?: ReplyDocument[], state = "complete") => {
  const message = { session_id: "s", state, documents } as unknown as Message;
  return renderToStaticMarkup(<WroteLine message={message} />)
    .replace(/[\u2068\u2069]/g, "")
    .split("</li>")
    .map((line) => line.replace(/<[^>]*>/g, ""))
    .filter((line) => line !== "");
};

test("one line for each document that an agent wrote in, or wants to change", () => {
  expect(lines([doc("The plan", 3), doc("A", null)])).toEqual([
    "The plan Plan, now version 3",
    "A Suggests a change to this plan",
  ]);
  // Also when the reply broke off after that.
  expect(lines([doc("B")], "interrupted")).toEqual(["B New plan"]);
});

test("nothing is said where there is nothing to say", () => {
  expect(lines(undefined)).toEqual([]);
  expect(lines([])).toEqual([]);
});

test("one that was deleted has no title and leads nowhere", () => {
  const message = {
    session_id: "s",
    documents: [{ id: "x", title: "purged", version: 2 }],
  } as unknown as Message;
  const html = renderToStaticMarkup(<WroteLine message={message} />);
  expect(html).toContain("The plan document for this was deleted.");
  expect(html).not.toContain("<a");
});

test("a title is a text, and the way to the document is an address in the app", () => {
  const message = {
    session_id: "s",
    documents: [{ ...doc("<b>The plan</b>"), id: "d" }],
  } as unknown as Message;
  const html = renderToStaticMarkup(<WroteLine message={message} />);
  expect(html).toContain("&lt;b&gt;The plan&lt;/b&gt;");
  expect(html).toContain('href="#/projects/session/s/plan/doc/d"');
});
