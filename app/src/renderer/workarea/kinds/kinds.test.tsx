import type { TabKind } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { KIND_WORDS, KindIcon } from "./icon.tsx";
import { factsOf, type Kind, kindOf, registerKind } from "./kinds.ts";

/** One that stands in for a kind that comes later. */
const standIn = (kind: TabKind, name = kind as string): Kind => ({
  kind,
  facts: () => ({ name, closes: "at_once" }),
  watch: () => () => {},
  Panel: () => null,
  keep: false,
});

const KINDS = Object.keys(KIND_WORDS) as TabKind[];
const iconOf = (kind: TabKind) => renderToStaticMarkup(KindIcon({ kind }));

test("kinds_register: only what the engine knows can be a kind, and each once", () => {
  for (const kind of ["browser", "Terminal", "", "toString", "__proto__"])
    expect(() => registerKind(standIn(kind as TabKind))).toThrow(
      `there is no kind of tab called ${kind}`,
    );
  registerKind(standIn("plan", "The plan"));
  expect(factsOf("plan", "any").name).toBe("The plan");
  expect(() => registerKind(standIn("plan", "Another plan"))).toThrow(
    "the kind plan is there already",
  );
  expect(factsOf("plan", "any").name).toBe("The plan");
});

test("a kind that nobody registered can still be closed, and the session can't", () => {
  expect(kindOf("file")).toBeUndefined();
  expect(factsOf("file", "x")).toEqual({ name: "File", closes: "at_once" });
  expect(factsOf("session", null).closes).toBe("never");
});

test("kind_icons_fixed: one icon for each kind, whatever is registered or said", () => {
  const icons = KINDS.map(iconOf);
  expect(new Set(icons).size).toBe(KINDS.length);
  const before = iconOf("thread");
  registerKind(standIn("thread", "Codex needs you"));
  expect(iconOf("thread")).toBe(before);
  // A name of one kind can be the word for another one.
  expect(iconOf("terminal")).not.toBe(iconOf("coding_run"));
});

test("kind_icons_fixed: it says its kind where no word is beside it", () => {
  const named = renderToStaticMarkup(
    KindIcon({ kind: "coding_run", named: true }),
  );
  expect(named).toContain('role="img" aria-label="Coding agent"');
  expect(iconOf("coding_run")).toContain('aria-hidden="true"');
});
