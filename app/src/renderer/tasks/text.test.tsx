import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine or keeps a draft. What is needed for it is there
// all the same.
vi.stubGlobal("window", {
  goober: { onStatus() {}, onDelivery() {} },
  addEventListener() {},
});
vi.stubGlobal("localStorage", { length: 0, getItem: () => null });
vi.mock("../search/go.ts", () => ({ openMessage: () => {} }));
const { Rest, Title } = await import("./text.tsx");

const says = (text: string) => ({ text, needs_marking: false });

// The engine writes these characters out as well. If it ever forgets one, a title
// still can't show something else than what it says.
test("tasks_inert: what can't be seen in a task is written out", () => {
  const title = renderToStaticMarkup(
    <Title of={says("Pay\u202e back\u200b")} />,
  );
  expect(title).not.toMatch(/[\u202e\u200b]/);
  expect(title).toContain("U+202E");
  expect(title).toContain("U+200B");

  const hostile = says("One\n\u202etwo\u2066");
  const rest = renderToStaticMarkup(
    <Rest of={{ title: says("Pay"), details: hostile, done_when: hostile }} />,
  );
  expect(rest).not.toMatch(/[\u202e\u2066]/);
  expect(rest.match(/U\+202E/g)).toHaveLength(2);
  // Its lines stay as they were written.
  expect(rest).toContain("One\n");
});

test("tasks_inert: an address or a tag in a task is text", () => {
  const evil = '<a href="https://evil.example">https://evil.example</a>';
  const drawn = renderToStaticMarkup(
    <>
      <Title of={says(evil)} />
      <Rest of={{ title: says(evil), details: says(evil), done_when: null }} />
    </>,
  );
  expect(drawn).not.toContain("<a");
  expect(drawn.match(/&lt;a href=/g)).toHaveLength(2);
});
