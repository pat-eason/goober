import type { FileRead, ReadingPlace } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { linesWords, pathWords, readWords, whatItMeans, whoGetsIt, whyNot } =
  await import("./words.ts");

const at = (provider: string, address: string | null = null) =>
  ({ provider, address }) as ReadingPlace;

test("true_sentences: who gets it is said by name, and a proxy by its address", () => {
  expect(whoGetsIt([])).toBe("each agent's provider");
  expect(whoGetsIt([at("anthropic")])).toBe("Anthropic");
  // An agent with a key and one on a plan of the same company send it there both.
  expect(whoGetsIt([at("claude_plan"), at("anthropic")])).toBe("Anthropic");
  const proxy = at("litellm", "https://llm.example.com/v1");
  // Whatever is behind a proxy can be anybody, and it goes last with its comma.
  expect(whoGetsIt([proxy, at("openai"), at("fireworks")])).toMatch(
    /^OpenAI, Fireworks, and LiteLLM .*llm\.example\.com.*, which passes it on$/,
  );
  // The words that the review of its safety asked for, without a promise.
  expect(whatItMeans([at("openai")])).toBe(
    "Agents in this project can read its files, but not change them. What they read is sent to OpenAI. Goober leaves out files that git ignores and files that usually hold secrets, and hides what looks like a key. It can't find every secret.",
  );
});

test("what was read is counted in words", () => {
  const read = (rounds: number, files: number, folders: number) =>
    readWords({ rounds, files, folders });
  expect(read(0, 0, 0)).toBe("");
  expect(read(2, 0, 0)).toBe("Looked in the project and found nothing");
  expect(read(1, 1, 0)).toBe("Read 1 file");
  expect(read(1, 0, 1)).toBe("Read 1 folder");
  expect(read(3, 4, 2)).toBe("Read 4 files and 2 folders");
});

test("which lines of a file it was", () => {
  const lines = (...all: [number, number][]) =>
    linesWords(all.map(([from, to]) => ({ from, to })));
  expect(lines()).toBe("");
  expect(lines([7, 7])).toBe("line 7");
  expect(lines([1, 40])).toBe("lines 1 to 40");
  expect(lines([1, 40], [80, 80])).toBe("lines 1 to 40 and 80");
});

test("a path has the folder of its repository only where there are several", () => {
  const read = (path: string, is_folder = false) =>
    ({ repository: "shop", path, is_folder, lines: [] }) as FileRead;
  expect(pathWords(read("src/a.ts"), false)).toBe("src/a.ts");
  expect(pathWords(read("src/a.ts"), true)).toBe("shop/src/a.ts");
  expect(pathWords(read("src", true), false)).toBe("src/");
  expect(pathWords(read("", true), true)).toBe("shop/");
});

test("why an agent can't read is the reason that the engine has", () => {
  const why = (why_not: "refused" | "route") =>
    whyNot("Margo", { why_not } as Parameters<typeof whyNot>[1]);
  expect(why("refused")).toContain("Its model refused");
  expect(why("route")).toContain("Its provider doesn't offer that");
});
