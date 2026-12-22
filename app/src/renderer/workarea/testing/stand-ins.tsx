// The app with parts of a plan that it doesn't have yet, so that a test sees how
// any of them behaves. A file is something to type into here, which shows whether
// the panel of a tab is kept. It is built beside the app and is never in it: see
// bench/prod/build.ts.

import type { TabKind } from "@goober/protocol";
import { useEffect, useRef } from "react";
import { type PanelProps, registerKind } from "../kinds/kinds.ts";
import { openTab } from "../open-tab.ts";
import {
  registerHandoffStep,
  registerPlanPart,
  type Watched,
} from "../plan/parts.ts";

declare global {
  interface Window {
    standIns: typeof standIns;
  }
}

const LATER: readonly TabKind[] = ["file"];

const names = new Map<string, string>();
const listeners = new Set<() => void>();

/** An answer that never changes. */
const always = <T,>(is: T): Watched<T> => ({
  watch: () => () => {},
  now: () => is,
});

const standIns = {
  openTab,
  registerKind,
  /** As if the user had named what this tab shows. */
  name(ref: string, name: string): void {
    names.set(ref, name);
    for (const listener of listeners) listener();
  },
  /** One part more in every plan, above the tasks, and what a plan leads to. */
  addToPlan(): void {
    const covers = always({ here: 2, others: 1, none: 0 });
    const groups = always(new Map());
    registerPlanPart({
      id: "notes",
      label: "Notes",
      order: 10,
      nouns: ["note", "notes"],
      covers: () => covers,
      Panel: () => <p>Two notes of this session.</p>,
      groups: () => groups,
      Group: () => <p>Notes of one plan.</p>,
    });
    registerHandoffStep({
      Action: ({ go }) => (
        <button type="button" onClick={go}>
          Go on from here
        </button>
      ),
      Panel: ({ back }) => (
        <>
          <h2 tabIndex={-1}>Where the plan leads</h2>
          <button type="button" onClick={back}>
            Back to the plan
          </button>
        </>
      ),
    });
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
