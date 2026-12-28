// How the panes would stand after a move, over how they stand now. For the mouse
// while something is dragged, and for the keys while a place is chosen.
//
// What is in the tabs stays where it is below this, with the size that it has. A
// pane that changes is drawn as a frame with its row of tabs and the name of what
// would be in it, and one that stays as it is can still be seen.

import type { LayoutNode, LayoutTab, WaitingMark } from "@goober/protocol";
import { useId } from "react";
import { KindIcon } from "../kinds/icon.tsx";
import { fullName } from "../kinds/kinds.ts";
import type { Rect } from "../layout/panes.ts";
import type { Move, Plan } from "../layout/plan-drop.ts";
import type { ShownPane } from "../layout/shown.ts";
import { frontOf, stackOf } from "../layout/tree.ts";
import { type DrawnTab, type RowProps, TabRow } from "../tab-row.tsx";
import { panesAfter } from "./places.ts";
import "./drag.css";

export interface PreviewProps {
  /** As it is now, and how that is shown. */
  layout: LayoutNode;
  panes: readonly ShownPane[];
  room: Rect;
  /** One pane fills the area. */
  isFilled: boolean;
  othersWait: WaitingMark | undefined;
  used: readonly string[];
  draw: (tab: LayoutTab) => DrawnTab;
}

const nothing = () => {};
/** Nobody can use this row. It is a picture of one. */
const PICTURE = {
  renaming: undefined,
  tip: undefined,
  tips: {
    enter: nothing,
    over: nothing,
    out: nothing,
    focus: nothing,
    blur: nothing,
    used: nothing,
  },
  keyOf: () => undefined,
  showsNumbers: false,
  show: nothing,
  close: nothing,
  menu: undefined,
  openMenu: nothing,
  startRenaming: nothing,
  keep: nothing,
  rename: nothing,
  showAll: nothing,
  grab: nothing,
  canMove: false,
  held: undefined,
} satisfies Partial<RowProps>;

const isSameRect = (one: Rect, other: Rect): boolean =>
  one.x === other.x &&
  one.y === other.y &&
  one.width === other.width &&
  one.height === other.height;

export function Preview({
  move,
  plan,
  ...now
}: PreviewProps & {
  move: Pick<Move, "what" | "to"> | undefined;
  /** Undefined while the pointer is at no place. It stays ready for the next. */
  plan: Plan | undefined;
}) {
  const uid = useId();
  const { layout, panes, draw } = now;
  const isOn = move !== undefined && plan !== undefined;
  const shown = isOn ? panesAfter(now, move, plan) : panes;
  const front =
    move &&
    ("tab" in move.what
      ? move.what.tab
      : stackOf(layout, move.what.stack)?.active);
  // It is the one that the user goes on with.
  const used =
    front && isOn
      ? [front, ...now.used.filter((id) => id !== front)]
      : now.used;
  const isAlone = now.isFilled && shown.length === 1;
  return (
    <div
      className="drag-frames"
      data-on={isOn || undefined}
      inert
      aria-hidden="true"
    >
      {shown.map(({ stack, rect }) => {
        const before = panes.find((pane) => pane.stack.id === stack.id);
        const tab = frontOf(stack);
        const each = tab && draw(tab);
        const lands = isOn && tab !== undefined && tab.id === front;
        const isAsBefore =
          before !== undefined &&
          isSameRect(before.rect, rect) &&
          before.stack.active === stack.active;
        return (
          <div
            key={stack.id}
            className="drag-frame"
            data-stack={stack.id}
            data-lands={lands || undefined}
            data-as-before={isAsBefore || undefined}
            style={{
              marginInlineStart: rect.x,
              marginBlockStart: rect.y,
              width: rect.width,
              height: rect.height,
            }}
          >
            <TabRow
              {...PICTURE}
              stack={stack}
              tabs={stack.tabs.map(draw)}
              used={used}
              width={rect.width}
              isInUse={lands}
              isFilled={isAlone}
              othersWait={now.othersWait}
              idOf={({ id }, part) => `${uid}${id}${part ?? ""}`}
            />
            <div className="drag-body">
              {each && !isAsBefore && (
                <>
                  <KindIcon kind={each.tab.kind} />
                  <bdi>{fullName(each.facts)}</bdi>
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
