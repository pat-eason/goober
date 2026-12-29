import { beforeEach, expect, test, vi } from "vitest";

beforeEach(() => vi.resetModules());

const Nothing = () => null;

test("a conversation leads to one place at most, and nobody can take it over", async () => {
  const { registerLeadsTo } = await import("./leads-to.ts");
  const way = {
    FromTop: Nothing,
    FromThread: Nothing,
    FromMessage: Nothing,
    InWords: Nothing,
  };
  registerLeadsTo(way);
  expect(() => registerLeadsTo(way)).toThrow("leads somewhere already");
});
