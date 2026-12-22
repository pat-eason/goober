import { expect, test } from "vitest";
import {
  formatDollars,
  parseDollars,
  roundDollars,
  showDollars,
  spentDollars,
} from "./money.ts";

test("dollars become whole millionths", () => {
  for (const [text, micro] of [
    ["2", 2_000_000],
    ["2.5", 2_500_000],
    ["2.50", 2_500_000],
    [" $10 ", 10_000_000],
    [".5", 500_000],
    ["7.", 7_000_000],
    ["0", 0],
    ["0.000001", 1],
    // Neither of these is exact as a decimal number times a million.
    ["1.005", 1_005_000],
    ["4.35", 4_350_000],
    ["1000000", 1_000_000_000_000],
    ["007.1", 7_100_000],
  ] as const)
    expect(parseDollars(text), text).toBe(micro);
});

test("what is not an amount is not guessed at", () => {
  for (const text of [
    "",
    " ",
    "$",
    ".",
    "-1",
    "+1",
    "1e3",
    "2,50",
    "1,000",
    "2.5.0",
    "0.0000001",
    "1000000.01",
    "9999999",
    "12345678",
    "0x10",
    "two",
    "٢",
  ])
    expect(parseDollars(text), text).toBeUndefined();
});

test("an amount is shown as it is stored", () => {
  for (const [micro, text] of [
    [0, "0.00"],
    [1, "0.000001"],
    [2_500_000, "2.50"],
    [375_000, "0.375"],
    [10_000_000, "10.00"],
    [1_000_000_000_000, "1000000.00"],
    [1_234_560, "1.23456"],
  ] as const) {
    expect(formatDollars(micro)).toBe(text);
    expect(parseDollars(text)).toBe(micro);
  }
  // Every digit at every place, there and back.
  for (let place = 1; place <= 1e11; place *= 10)
    for (let digit = 1; digit < 10; digit++) {
      const micro = digit * place;
      expect(parseDollars(formatDollars(micro))).toBe(micro);
    }
});

test("a cost has two digits that count, and is never less than it was", () => {
  for (const [micro, text] of [
    [0, "$0.00"],
    [1, "$0.0001"],
    [100, "$0.0001"],
    [101, "$0.0002"],
    [600, "$0.0006"],
    [650, "$0.0007"],
    [3_604, "$0.0037"],
    [9_999, "$0.01"],
    [10_882, "$0.011"],
    [96_044, "$0.097"],
    [100_000, "$0.10"],
    [614_201, "$0.62"],
    [990_001, "$1.00"],
    [1_000_000, "$1.00"],
    [12_345_678, "$12.35"],
    [1_000_000_000_000, "$1000000.00"],
  ] as const)
    expect(roundDollars(micro), String(micro)).toBe(text);
  // What was spent is as it was, when it is less than anything to speak of.
  expect([0, 1, 99, 100, 650].map(spentDollars)).toEqual([
    "$0.00",
    "less than $0.0001",
    "less than $0.0001",
    "$0.0001",
    "$0.0007",
  ]);
});

test("a sum never looks smaller than one of its parts", () => {
  let before = 0;
  for (let micro = 1; micro < 2_000_000; micro += micro < 20_000 ? 1 : 997) {
    const shown = parseDollars(roundDollars(micro)) ?? 0;
    if (shown < Math.max(before, micro)) expect(micro).toBe(shown);
    before = shown;
  }
});

test("an amount for reading", () => {
  expect(showDollars(10_000_000)).toBe("$10");
  expect(showDollars(2_500_000)).toBe("$2.50");
});
