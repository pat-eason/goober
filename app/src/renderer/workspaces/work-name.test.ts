import { expect, test } from "vitest";
import { nameFromWork } from "./work-name.ts";

test("the first sentence is the name, as it was written", () => {
  const names = {
    "Discounted carts are sometimes a cent out":
      "Discounted carts are sometimes a cent out",
    "The refund rounds down. It should round up.": "The refund rounds down",
    "  the search   is slow!  ": "the search is slow",
    "Why does the total change? I saw it twice.": "Why does the total change",
    "Hi! The refund rounds down. Can you look?": "The refund rounds down",
    "Hi there, the refund rounds down": "the refund rounds down",
    "@margo hello! The refund rounds down": "The refund rounds down",
    "Hey API keys are refused": "Hey API keys are refused",
    "Hello world is printed twice": "Hello world is printed twice",
    "Move to v2.1 of the API, e.g. for refunds. Then test it.":
      "Move to v2.1 of the API, e.g. for refunds",
    "# Gift cards\n\nThey should work with a discount.": "Gift cards",
    "- [ ] Round once, at the end": "Round once, at the end",
    "/review @margo the rounding in `cart.ts`": "the rounding in cart.ts",
    "割引の合計が合わない。直したい。": "割引の合計が合わない",
    "Größe der Gutscheine": "Größe der Gutscheine",
  };
  for (const [text, name] of Object.entries(names))
    expect(nameFromWork(text), text).toBe(name);
});

test("a long one ends with a word, and not with one that asks for more", () => {
  const long =
    "Discounted carts are sometimes a cent out when the coupon and the gift card are both used";
  const name = nameFromWork(long) ?? "";
  expect(name).toBe(
    "Discounted carts are sometimes a cent out when the coupon",
  );
  expect(long.startsWith(`${name} `)).toBe(true);
  expect([...(nameFromWork("a".repeat(200)) ?? "")]).toHaveLength(60);
});

test("a ticket is its key and title, alone and in a sentence", () => {
  const link =
    "https://linear.app/acme/issue/ABC-455/dedupe-webhook-deliveries";
  const title = "ABC-455 Dedupe webhook deliveries";
  expect(nameFromWork(link)).toBe(title);
  expect(nameFromWork(`Look at ${link}. It is urgent.`)).toBe(
    `Look at ${title}`,
  );
  expect(nameFromWork("ABC-455 rounding is off")).toBe(
    "ABC-455 rounding is off",
  );
  expect(nameFromWork("ABC-455")).toBe("ABC-455");
  expect(nameFromWork("https://example.com/")).toBeUndefined();
});

test("nothing is made up where there is no name in it", () => {
  for (const text of ["", "  \n ", "...", "/review", "🙂", "---"])
    expect(nameFromWork(text), text).toBeUndefined();
});

test("what nobody sees is not in it, unless a word is written with it", () => {
  expect(nameFromWork("The refund\u{202e} rounds\u{200b}\u{7} down")).toBe(
    "The refund rounds down",
  );
  const persian = "می\u{200c}خواهم سبد خرید درست شود";
  expect(nameFromWork(persian)).toBe(persian);
});

test("what a folder can't be called is left out of it", () => {
  expect(nameFromWork("Fix the -- flag")).toBe("Fix the - flag");
  expect(nameFromWork("--help is wrong")).toBe("help is wrong");
});
