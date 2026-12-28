import { expect, test } from "vitest";
import { priceOf } from "./words.ts";

const price = (
  most_micro_usd: number | null,
  asks_at_micro_usd: number | null = null,
  on_plan = false,
) => priceOf({ on_plan, most_micro_usd, asks_at_micro_usd });

test("what a reply costs is what somebody pays without another click", () => {
  expect(price(130_000)).toBe("The reply costs $0.13 at most.");
  expect(price(16_290_000, 2_000_000)).toBe(
    "The reply costs $2 at most, unless you allow more.",
  );
  expect(price(130_000, 2_000_000)).toBe("The reply costs $0.13 at most.");
});

test("a price that nobody knows is no number", () => {
  const unknown = "Nobody has told Goober what this model costs.";
  expect(price(null)).toBe(unknown);
  expect(price(null, 2_000_000)).toBe(`${unknown} It asks you again at $2.`);
  expect(price(null, null, true)).toBe("Your plan pays for the reply.");
});
