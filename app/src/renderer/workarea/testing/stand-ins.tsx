// The app with kinds of tabs that it doesn't have yet, so that a test sees how
// any kind opens, moves and closes. A file is one to type into here, which shows
// whether its panel is kept. It is built beside the app and is never in it: see
// bench/prod/build.ts.

import type { TabKind } from "@goober/protocol";
import { useEffect, useRef } from "react";
import { type PanelProps, registerKind } from "../kinds/kinds.ts";
import { openTab } from "../open-tab.ts";

declare global {
  interface Window {
    standIns: typeof standIns;
  }
}

const LATER: readonly TabKind[] = ["plan", "file"];

const names = new Map<string, string>();
const listeners = new Set<() => void>();

const standIns = {
  openTab,
  registerKind,
  /** As if the user had named what this tab shows. */
  name(ref: string, name: string): void {
    names.set(ref, name);
    for (const listener of listeners) listener();
  },
};
window.standIns = standIns;

/** Something to type into, which has the keyboard when the user turns to it. */
function Panel({ facts, turned }: PanelProps) {
  const field = useRef<HTMLTextAreaElement>(null);
  const before = useRef(0);
  useEffect(() => {
    if (turned !== before.current) field.current?.focus();
    before.current = turned;
  }, [turned]);
  return (
    <div className="work-empty">
      <textarea ref={field} className="input" aria-label={facts.name} />
    </div>
  );
}

for (const kind of LATER)
  registerKind({
    kind,
    facts: (ref) => ({
      name: names.get(ref ?? "") ?? `A ${kind}`,
      closes: "at_once",
    }),
    watch(changed) {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    Panel,
    keep: true,
  });

await import("../../main.tsx");
