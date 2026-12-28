import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });
const { editorOf } = await import("./editors.ts");

test("without a choice, and with one that is gone, it is the first", () => {
  const code = { id: "vscode", name: "Visual Studio Code" };
  const zed = { id: "zed", name: "Zed" };
  expect(editorOf([code, zed], "zed")).toBe(zed);
  expect(editorOf([code, zed], "first")).toBe(code);
  expect(editorOf([code, zed], "nova")).toBe(code);
  expect(editorOf([], "zed")).toBeUndefined();
});
