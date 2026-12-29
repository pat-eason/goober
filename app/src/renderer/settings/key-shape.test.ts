import { expect, test } from "vitest";
import { isWholeKey } from "./key-shape.ts";
import type { Company } from "./providers.ts";

test("only all of a key of that company counts as one", () => {
  const rest = "x".repeat(40);
  const keys: [Company, string][] = [
    ["anthropic", `sk-ant-api03-${rest}`],
    ["openai", `sk-proj-${rest}`],
    ["openai", `sk-${rest}`],
    ["fireworks", `fw_${rest}`],
  ];
  const all: Company[] = ["anthropic", "openai", "fireworks"];
  for (const [company, key] of keys) {
    expect(all.filter((each) => isWholeKey(each, key))).toEqual([company]);
    // Something else around it, a part of it, or two of them.
    for (const wrong of [`${key} and`, key.slice(0, 12), `${key}\n${key}`, ""])
      expect(isWholeKey(company, wrong), wrong).toBe(false);
  }
  // Somebody else's, and a password.
  for (const wrong of [`sk-or-v1-${rest}`, `ghp_${rest}`, "correct horse"])
    expect(
      all.some((each) => isWholeKey(each, wrong)),
      wrong,
    ).toBe(false);
});
