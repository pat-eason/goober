// Plain terminals as tabs. Goober doesn't follow what runs in one, whatever it
// is, so it is called a shell and nothing else.

import type { Terminal } from "@goober/protocol";
import { useEffect } from "react";
import { create } from "zustand";
import { explain } from "../nav/data/problems.ts";
import { Confirm } from "../settings/parts/confirm.tsx";
import { toast } from "../settings/parts/messages.ts";
import { hasAttention, useAttention } from "./attention.ts";
import { closeTerminal, openShell, useTerminal, useTerminals } from "./data.ts";
import { TerminalPane } from "./pane.tsx";
import { keyOf, type Tab, useTabs } from "./tabs/layout.ts";
import type { PanelProps, TabKind } from "./tabs/workbench.tsx";

/** What the program in a terminal calls itself, by the terminal's id. */
const useTitles = create<Record<string, string>>()(() => ({}));

/** Small numbers, so that several shells can be told apart. */
const numbers = new Map<string, number>();
function numberOf(id: string): number {
  const before = numbers.get(id);
  if (before !== undefined) return before;
  const taken = new Set(numbers.values());
  let free = 1;
  while (taken.has(free)) free += 1;
  numbers.set(id, free);
  return free;
}

const nameOf = (id: string) => `Shell ${numberOf(id)}`;

function Label({ id }: { id: string }) {
  const title = useTitles((all) => all[id]);
  const rings = useAttention((all) => all.has(id));
  const over = useTerminal(id)?.state !== "running";
  return (
    <>
      <span>{nameOf(id)}</span>
      {over && <span className="tab-more">ended</span>}
      {!over && title && (
        // Whoever wrote what the program printed chose this.
        <bdi className="tab-more" title={title}>
          {title}
        </bdi>
      )}
      {rings && (
        <span className="tab-ring">
          <span className="unseen">wants your attention</span>
        </span>
      )}
    </>
  );
}

const Panel = ({ id, shown, turned, close }: PanelProps) => (
  <TerminalPane
    key={id}
    id={id}
    name={nameOf(id)}
    shown={shown}
    turned={turned}
    onTitle={(title) => useTitles.setState({ [id]: title })}
    onClose={close}
  />
);

async function close(id: string): Promise<void> {
  await closeTerminal(id);
  numbers.delete(id);
  hasAttention(id);
}

/** Closes at once when nothing runs any more, and asks otherwise. */
function Closing({ id, done }: { id: string; done: () => void }) {
  const running = useTerminal(id)?.state === "running";
  // biome-ignore lint/correctness/useExhaustiveDependencies: as it is when the user wants to close it.
  useEffect(() => {
    if (running) return;
    close(id)
      .catch((error) => toast({ text: explain(error) }))
      .finally(done);
  }, []);
  if (!running) return null;
  return (
    <Confirm
      title={`End ${nameOf(id)}?`}
      action="End it"
      run={() => close(id)}
      close={done}
    >
      <p>
        Whatever runs in it ends too, and what is on its screen is gone. Goober
        can't see whether that would lose something.
      </p>
    </Confirm>
  );
}

export const SHELL: TabKind = { kind: "shell", Label, Panel, Closing };

const tabOf = (id: string): Tab => ({ kind: SHELL.kind, id });

const belongsTo =
  (project: string | undefined) =>
  ({ owner, project_id }: Terminal): boolean =>
    owner === "shell" && project_id === (project ?? null);

/**
 * The shells of a project as tabs, and how to open one. Without a project those
 * of the home folder. `place` is that of the `Workbench` they are in.
 */
export function useShells(
  place: string,
  project?: string,
): { tabs: Tab[]; open: { label: string; run: () => Promise<Tab> } } {
  const terminals = useTerminals();
  const { layout } = useTabs(place);
  const here = new Set(layout.tabs.map(keyOf));
  const tabs = [...terminals.values()]
    .filter(belongsTo(project))
    .filter(
      ({ id, screen, state }) =>
        // One that has just started may not have a screen yet, and one that has
        // ended keeps it until it is closed.
        state === "running" ||
        screen !== null ||
        // One that was lost with its engine has none. It stays only where the
        // user has it open, to say what happened.
        (state === "lost" && here.has(keyOf(tabOf(id)))),
    )
    .sort((a, b) => a.created_at - b.created_at)
    .map(({ id }) => tabOf(id));
  return {
    tabs,
    open: {
      label: "Open a terminal",
      run: async () => tabOf(await openShell(project)),
    },
  };
}
