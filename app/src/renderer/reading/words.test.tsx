import type { FileRead, ReadingPlace } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const {
  canAlsoRead,
  linesWords,
  pathWords,
  readWords,
  whatItMeans,
  whoGetsIt,
  whoReads,
  whyNot,
} = await import("./words.ts");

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
    "They can't change anything. What they read is sent to OpenAI. Goober leaves out files that git ignores and hides most secrets, but it can't find every one.",
  );
});

test("somebody new is named with the projects and the company, but not more than two projects", () => {
  expect(canAlsoRead(["Sol"], ["Pond"], at("chatgpt"))).toBe(
    "Sol can also read the files of Pond. What it reads goes to OpenAI.",
  );
  expect(canAlsoRead(["Sol", "Finch"], ["Pond", "Harbor"], at("openai"))).toBe(
    "Sol and Finch can also read the files of Pond and Harbor. What they read goes to OpenAI.",
  );
  const five = ["Pond", "Harbor", "Mill", "Shop", "Yard"];
  expect(canAlsoRead(["Sol"], five, at("claude_plan"))).toBe(
    "Sol can also read the files of Pond, Harbor, and 3 more. What it reads goes to Anthropic.",
  );
  // A project that is called after the work.
  expect(canAlsoRead(["Sol"], ["Carts are a cent out"], at("openai"))).toBe(
    'Sol can also read the files of "Carts are a cent out". What it reads goes to OpenAI.',
  );
});

test("the settings name each agent with its company", () => {
  expect(
    whoReads([
      { name: "Margo", place: at("claude_plan") },
      { name: "Sol", place: at("chatgpt") },
    ]),
  ).toBe("Agents here now: Margo (Anthropic) and Sol (OpenAI).");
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
