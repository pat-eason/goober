import type { ChangedFile, LayoutNode } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
/** Which file each tab is about. */
const files = new Map<string, { folder_id: string; path: string }>();
vi.mock("../../files/data/known.ts", () => ({
  fileBy: (id: string) => files.get(id),
  pathOf: ({ path }: { path: string }) => path,
}));
vi.mock("../../workarea/data/areas.ts", () => ({}));
vi.mock("../../drawer/data/changes.ts", () => ({}));
const { nearest, openIn } = await import("./files-near.ts");

const changed = (path: string, more: Partial<ChangedFile> = {}): ChangedFile =>
  ({
    path,
    kind: "modified",
    hidden: null,
    secrets_hint: false,
    ...more,
  }) as ChangedFile;

test("open files come first, and none is there twice", () => {
  const found = nearest(
    "ws_1",
    ["src/b.ts", "a.ts"],
    [changed("a.ts"), changed("src/c.ts")],
  );
  expect(found.map(({ path }) => path)).toEqual([
    "src/b.ts",
    "a.ts",
    "src/c.ts",
  ]);
  expect(found[0]).toEqual({
    id: "ws_1/src/b.ts",
    name: "b.ts",
    folder: "src",
    path: "src/b.ts",
  });
});

test("there are six at most", () => {
  const many = Array.from({ length: 9 }, (_, at) => changed(`${at}.ts`));
  expect(nearest("ws_1", ["open.ts"], many)).toHaveLength(6);
});

test("what can't be looked at, or usually has secrets in it, isn't suggested", () => {
  const all = [
    changed("gone.ts", { kind: "deleted" }),
    changed("inner", { kind: "nested" }),
    changed(".env", { secrets_hint: true }),
    changed("a`b.ts"),
    changed("new.ts", { kind: "added" }),
  ];
  expect(nearest("ws_1", [], all).map(({ path }) => path)).toEqual(["new.ts"]);
});

test("the tabs are those of this folder, and the last one used is first", () => {
  const tab = (id: string, ref: string, kind = "file") => ({ id, ref, kind });
  files.set("f1", { folder_id: "ws_1", path: "one.ts" });
  files.set("f2", { folder_id: "ws_1", path: "two.ts" });
  files.set("f3", { folder_id: "ws_2", path: "elsewhere.ts" });
  const tabs = [
    tab("t1", "f1"),
    tab("t2", "f2"),
    tab("t3", "f3"),
    tab("t4", "s", "session"),
  ];
  const layout = { stack: { id: "p", tabs, active: "t1" } };
  const state = {
    layout: layout as unknown as LayoutNode,
    used: ["t4", "t2"],
  };
  expect(openIn(state, "ws_1")).toEqual(["two.ts", "one.ts"]);
  expect(openIn({ layout: undefined, used: [] }, "ws_1")).toEqual([]);
});
