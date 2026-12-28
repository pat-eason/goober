// Taking coding tools that are over off the list without going to them. Whoever has
// their terminal in front of them has looked at them as well: see
// workarea/data/seen.ts. Nothing is said to the tool, and nothing that it did changes.

import type { InboxItem } from "@goober/protocol";
import type { MouseEvent, RefObject } from "react";
import { toast } from "../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { dismiss } from "./data/inbox.ts";
import type { List } from "./view.ts";
import { dismissAll, dismissedAll } from "./words.ts";

/** Does it while the keyboard is in the item. */
export const DISMISS_KEY = "d";

/** The second half of a double click was meant for the item that was here before. */
const isOne = ({ detail }: MouseEvent): boolean => detail < 2;

export const DismissButton = ({
  ref,
  busy,
  dismiss,
}: {
  ref: RefObject<HTMLButtonElement | null>;
  busy: boolean;
  dismiss: () => void;
}) => (
  <Button
    ref={ref}
    weight="quiet"
    busy={busy}
    data-dismiss=""
    aria-keyshortcuts={DISMISS_KEY.toUpperCase()}
    onClick={(event) => {
      if (isOne(event)) dismiss();
    }}
  >
    Dismiss
    <span className="waiting-key" aria-hidden="true">
      {DISMISS_KEY.toUpperCase()}
    </span>
  </Button>
);

/** For all that are in one line, once the user has them in front of them. */
export function DismissAll({
  items,
  list,
}: {
  items: readonly InboxItem[];
  list: List;
}) {
  const { busy, problem, run } = useAction("Not dismissed.");
  const leave = async () => {
    const { count, inbox } = await dismiss(items);
    list.update(undefined, inbox);
    if (count > 0) toast({ text: dismissedAll(count) });
  };
  return (
    <>
      <Button
        weight="quiet"
        busy={busy}
        onClick={(event) => {
          if (isOne(event)) void run(leave);
        }}
      >
        {dismissAll(items.length)}
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}
