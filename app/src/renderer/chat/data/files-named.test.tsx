import type { SearchHit, SearchResults } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { endsLike, filesFrom } = await import("./files-named.ts");

const hit = (path: string) => ({ id: `ws_1/${path}` }) as SearchHit;
const found = (...paths: string[]): SearchResults => ({
  seq: 1,
  rebuilding: false,
  groups: [{ kind: "file", total: paths.length, hits: paths.map(hit) }],
});

test("a file has a name, and the folder that it is in", () => {
  expect(filesFrom(found("src/pay/fees.ts", "README.md"))).toEqual([
    {
      id: "ws_1/src/pay/fees.ts",
      name: "fees.ts",
      folder: "src/pay",
      path: "src/pay/fees.ts",
    },
    { id: "ws_1/README.md", name: "README.md", folder: "", path: "README.md" },
  ]);
});

test("a name that would end the code around it, or isn't what it looks like, is left out", () => {
  const all = found("a`b.ts", "src/\u{202e}gnp.ts", "a\nb.ts", "my notes.md");
  expect(filesFrom(all).map(({ path }) => path)).toEqual(["my notes.md"]);
});

test("a file is found by the end of its path, where a name begins", () => {
  const all = found("src/a/pay.ts", "src/b/pay.ts", "src/repay.ts", "pay.ts");
  const like = (end: string, folder = "ws_1") => endsLike(all, folder, end);
  expect(like("a/pay.ts")).toEqual(["src/a/pay.ts"]);
  expect(like("repay.ts")).toEqual(["src/repay.ts"]);
  // Which of these somebody has meant is for them to say.
  expect(like("pay.ts")).toEqual(["src/a/pay.ts", "src/b/pay.ts", "pay.ts"]);
  expect(like("Pay.ts")).toEqual([]);
  expect(like("repay.ts", "ws_2")).toEqual([]);
});
