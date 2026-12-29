// Going on with coding tools that ended in the middle of their work, from Home. A
// restart of the Mac ends all of them, and each has a conversation that is still
// there. They open where they were, and nothing is said to them: what they should
// do is typed by the user.

import type { InboxItem } from "@goober/protocol";
import { useEffect, useEffectEvent, useState } from "react";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button, useAction } from "../settings/parts/parts.tsx";
import { useRuns } from "../workarea/data/runs.ts";
import { goOnWithAll, tellWhyNot } from "../workarea/kinds/start-run.ts";
import { wayTo } from "./places.ts";
import type { List } from "./view.ts";
import { GO_ON, goesOnAgain, goOnWithThem } from "./words.ts";

/** Those whose conversation Goober knows. */
function useCanGoOn(items: readonly InboxItem[]): InboxItem[] {
  const runs = useRuns();
  return items.filter(
    ({ kind, about }) =>
      kind === "run_cut_off" && runs.get(about.run_id ?? "")?.can_resume,
  );
}

/** After so long the list is shown as it is. */
const LATE_MS = 5_000;

const runOf = ({ about }: InboxItem): string => about.run_id ?? "";

/** Start it again and go there, because something has to be typed into it. */
export function GoOn({ item }: { item: InboxItem }) {
  const [it] = useCanGoOn([item]);
  const { busy, run } = useAction();
  if (it === undefined) return null;
  const goOn = async () => {
    const failed = await goOnWithAll([runOf(it)]);
    for (const error of failed.values())
      return tellWhyNot(it.about.tool ?? "", error);
    await wayTo(it)?.go();
  };
  return (
    <Button weight="main" busy={busy} onClick={() => void run(goOn)}>
      {GO_ON}
    </Button>
  );
}

export const useCanGoOnWith = (item: InboxItem): boolean =>
  useCanGoOn([item]).length > 0;

/**
 * The same for several. The user stays on Home, and `going` tells which ones are on
 * their way, so that their line stays one line until all of them are there.
 */
export function GoOnWithAll({
  items,
  list,
  going,
  setGoing,
}: {
  /** All that have ended, also the one that is open. */
  items: readonly InboxItem[];
  list: List;
  going: ReadonlySet<string>;
  setGoing: (ids: ReadonlySet<string>) => void;
}) {
  const known = useCanGoOn(items);
  const { busy, run } = useAction();
  const [isStarted, setStarted] = useState(false);
  const waiting = new Set(list.now?.items.map(({ id }) => id));
  // The list hears of each a moment after it has started.
  const isDone = isStarted && ![...going].some((id) => waiting.has(id));
  const settle = useEffectEvent(() => {
    setStarted(false);
    setGoing(new Set());
    list.update(undefined);
  });
  useEffect(() => {
    if (isDone) settle();
  }, [isDone]);
  useEffect(() => {
    if (!isStarted) return;
    // One that ends again at once waits again, and nothing is on its way any more.
    const timer = setTimeout(settle, LATE_MS);
    return () => clearTimeout(timer);
  }, [isStarted]);
  if (known.length < 2 && !busy) return null;
  const goOn = async () => {
    setGoing(new Set(known.map(({ id }) => id)));
    const failed = await goOnWithAll(known.map(runOf));
    const there = known.filter((item) => !failed.has(runOf(item)));
    setGoing(new Set(there.map(({ id }) => id)));
    setStarted(true);
    if (there.length > 0) {
      const text = goesOnAgain(there.length);
      if (failed.size === 0) toast({ text });
      else announce(text);
    }
    // They fail for one reason, mostly: the tool isn't there any more.
    const [first] = known.filter((item) => failed.has(runOf(item)));
    if (first) tellWhyNot(first.about.tool ?? "", failed.get(runOf(first)));
  };
  return (
    <Button busy={busy || isStarted} onClick={() => void run(goOn)}>
      {goOnWithThem(going.size || known.length, items.length)}
    </Button>
  );
}
