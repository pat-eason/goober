import { describe, expect, it } from "vitest";
import { Places } from "./places.ts";

const all = (from: number, to: number) =>
  Array.from({ length: to - from }, (_, at) => from + at);

describe("Places", () => {
  it("without anything between them", () => {
    const places = new Places(10, 5);
    expect(all(0, 6).map((at) => places.topOf(at))).toEqual([
      0, 10, 20, 30, 40, 50,
    ]);
    expect([0, 9, 10, 49, 50, 500].map((top) => places.at(top))).toEqual([
      0, 0, 1, 4, 5, 5,
    ]);
    expect(places.height).toBe(50);
    expect([0, 1, 10, 41].map((top) => places.firstBelow(top))).toEqual([
      0, 1, 1, 5,
    ]);
  });

  it("with comments above the first row, between two and below the last", () => {
    const places = new Places(10, 4, [
      { key: "top", after: -1, height: 5 },
      { key: "a", after: 1, height: 100 },
      { key: "b", after: 1, height: 7 },
      { key: "end", after: 3, height: 3 },
    ]);
    // 0 top 5 | 0: 5 | 1: 15 | a: 25 | b: 125 | 2: 132 | 3: 142 | end: 152
    expect(all(0, 5).map((at) => places.topOf(at))).toEqual([
      5, 15, 132, 142, 155,
    ]);
    const tops = ["top", "a", "b", "end", "gone"];
    expect(tops.map((key) => places.topOfGap(key))).toEqual([
      0,
      25,
      125,
      152,
      undefined,
    ]);
    expect(places.height).toBe(155);
    expect(places.gapsIn(0, 2).map(({ key }) => key)).toEqual(["a", "b"]);
    expect(places.gapsIn(2, 4).map(({ key }) => key)).toEqual(["end"]);
    expect(places.gapsIn(-1, 0).map(({ key }) => key)).toEqual(["top"]);

    // Somewhere in a comment is the row that it is about.
    const at = (top: number) => places.at(top);
    expect([0, 4, 5, 14, 15, 24].map(at)).toEqual([0, 0, 0, 0, 1, 1]);
    expect([25, 124, 125, 131, 132, 141].map(at)).toEqual([1, 1, 1, 1, 2, 2]);
    expect([142, 151, 152, 154, 155].map(at)).toEqual([3, 3, 3, 3, 4]);
    expect([0, 6, 26, 133].map((top) => places.firstBelow(top))).toEqual([
      0, 1, 2, 3,
    ]);
  });

  it("each row is found where it is, whatever lies between them", () => {
    const gaps = all(0, 40).map((nth) => ({
      key: `${nth}`,
      after: nth * 1_250 + 3,
      height: 37 + nth,
    }));
    const places = new Places(18, 50_000, gaps);
    for (const at of [...all(0, 60), ...all(1_250, 1_260), 25_001, 49_999]) {
      const top = places.topOf(at);
      expect([places.at(top), places.at(top + 17)]).toEqual([at, at]);
      expect(places.firstBelow(top)).toBe(at);
    }
  });
});
