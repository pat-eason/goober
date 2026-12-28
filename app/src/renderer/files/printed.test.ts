import type { ProjectFolder } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {}, onMessage() {} } });
const { placesOf } = await import("./printed.ts");

const folder = (id: string, path: string, state = "ready") =>
  ({ id, state, path: { text: path } }) as ProjectFolder;
const all = [
  folder("shop", "/work/shop"),
  folder("build", "/work/shop/.builds/one"),
  folder("gone", "/work/gone", "missing"),
];
const at = (path: string, from = "/work/shop") =>
  placesOf(all, from, path).map((it) => `${it.folder}: ${it.path}`);

test("from where the program was started, or from the top of the drive", () => {
  expect(at("src/pay.ts")).toEqual(["shop: src/pay.ts"]);
  expect(at("./src/../pay.ts")).toEqual(["shop: pay.ts"]);
  expect(at("../pay.ts", "/work/shop/src")).toEqual(["shop: pay.ts"]);
  expect(at("/work/shop/pay.ts", "/")).toEqual(["shop: pay.ts"]);
});

test("a folder in another one is the one that is meant", () => {
  expect(at("pay.ts", "/work/shop/.builds/one")).toEqual(["build: pay.ts"]);
});

test("nothing outside of the project's folders, and none that isn't there", () => {
  for (const path of [
    "/etc/passwd",
    "../other/pay.ts",
    "../../../../../../etc/passwd",
    "/work/shopping/pay.ts",
    "/work/gone/pay.ts",
    "/work/shop",
    ".",
  ])
    expect(at(path), path).toEqual([]);
});

test("the two sides of a change by git are the same file", () => {
  expect(at("b/src/pay.ts")).toEqual([
    "shop: b/src/pay.ts",
    "shop: src/pay.ts",
  ]);
});
