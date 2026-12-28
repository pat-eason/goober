import { expect, test } from "vitest";
import { givenName } from "./names.ts";

test("title_cleaned_and_cut: a coding tool is called what it works on", () => {
  const given = (title: string | null) => givenName(title, "A Tool");
  expect(given("Round fees")).toEqual({
    name: "Round fees",
    given: { by: "A Tool", all: "Round fees" },
  });
  for (const nothing of [null, "", "  ", "a tool", "A Tool"])
    expect(given(nothing)).toBeUndefined();
  // The engine writes these out. If it ever forgets one, it is done here.
  expect(given("a\u202eb")?.name).toBe("a<U+202E>b");
  const long = `${"\u{1f600}".repeat(59)} and more`;
  expect(given(long)?.name).toBe(`${"\u{1f600}".repeat(59)}\u2026`);
  expect(given(long)?.given?.all).toBe(long);
  expect(given("x".repeat(60))?.name).toBe("x".repeat(60));
});
