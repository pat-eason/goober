// The button that takes an item off the list for a while. It is at the other end
// of the row than the answers, because it is none: nothing is said to anybody.

import type { InboxItem, InboxWait } from "@goober/protocol";
import { type RefObject, useState } from "react";
import { Button } from "../settings/parts/parts.tsx";
import { type Anchor, anchorOf, Menu } from "../workarea/menu.tsx";
import { type Choice, choicesFor } from "./later.ts";

/** Opens the menu while the keyboard is in the item. */
export const LATER_KEY = "l";

interface Opened {
  /** Another one for each menu, as long as the one before is not gone. */
  turn: number;
  at: Anchor;
  /** As it was then. If it changes meanwhile, the choice was not for that. */
  item: InboxItem;
  choices: readonly Choice[];
}

export function LaterButton({
  ref,
  item,
  wait,
  busy,
  choose,
}: {
  ref: RefObject<HTMLButtonElement | null>;
  item: InboxItem;
  wait: InboxWait;
  busy: boolean;
  choose: (item: InboxItem, choice: Choice) => void;
}) {
  const [opened, setOpened] = useState<Opened>();
  return (
    <>
      <Button
        ref={ref}
        weight="quiet"
        busy={busy}
        data-later=""
        aria-haspopup="menu"
        aria-expanded={opened !== undefined}
        aria-keyshortcuts={LATER_KEY.toUpperCase()}
        onClick={({ currentTarget }) =>
          setOpened({
            turn: (opened?.turn ?? 0) + 1,
            at: anchorOf(currentTarget),
            item,
            choices: choicesFor(wait, Date.now()),
          })
        }
      >
        Later
        <span className="waiting-key" aria-hidden="true">
          {LATER_KEY.toUpperCase()}
        </span>
      </Button>
      {/* The browser says a moment later that a menu was closed. Opened again
          before that, it has to be a new one: only a new one takes the keyboard,
          and without it the numbers would still answer what is behind it. */}
      {opened && (
        <Menu
          key={opened.turn}
          at={opened.at}
          label="Later"
          groups={[
            {
              items: opened.choices.map((choice) => ({
                id: choice.id,
                name: `${choice.name}, ${choice.aside}`,
                shown: choice.name,
                aside: choice.aside,
                run: () => choose(opened.item, choice),
              })),
            },
          ]}
          close={() => setOpened((now) => (now === opened ? undefined : now))}
        />
      )}
    </>
  );
}
