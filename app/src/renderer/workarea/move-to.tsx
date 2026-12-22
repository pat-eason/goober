// Where a tab or a whole pane can go, for the keyboard and for whoever would
// rather not drag. Only what makes a difference is offered, and what it leads to
// is decided in layout/plan-drop.ts.

import type { LayoutTab } from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";
import { explainCode } from "../nav/data/problems.ts";
import { Icon } from "../shell/icons.tsx";
import { newIds } from "./data/ids.ts";
import { isSameSpot, planFor } from "./drag/places.ts";
import { Preview, type PreviewProps } from "./drag/preview.tsx";
import { capital } from "./drag/words.ts";
import { KindIcon } from "./kinds/icon.tsx";
import type { Side } from "./layout/panes.ts";
import {
  type Move,
  type Moved,
  type Plan,
  type Spot,
  spotsFor,
  stepInRow,
} from "./layout/plan-drop.ts";
import { stacksOf, stackWith, tabsOf } from "./layout/tree.ts";
import { type Anchor, hide, Popover } from "./menu.tsx";
import { besideWords, countOf, outsideWords, paneWords } from "./words.ts";

const SIDES: readonly Side[] = ["left", "right", "top", "bottom"];

/** The part of the pane that it would get. */
const PART: Record<Side, string> = {
  left: "M3 4h4.500v8H3z",
  right: "M8.500 4H13v8H8.500z",
  top: "M3 4h10v3.500H3z",
  bottom: "M3 8.500h10V12H3z",
};

const PartIcon = ({ side }: { side?: Side | undefined }) => (
  <Icon>
    <rect x="1.500" y="2.500" width="13" height="11" rx="1.500" />
    <path d={side ? PART[side] : "M3 4h10v8H3z"} fill="currentColor" />
  </Icon>
);

interface Cell {
  to: Spot;
  /** What it does, on its own. */
  label: string;
  icon: ReactNode;
}

interface Row {
  id: string;
  head: ReactNode;
  /** With gaps, so that the same side is always in the same column. */
  cells: readonly (Cell | undefined)[];
}

export function MoveTo({
  at,
  what,
  view,
  nameOf,
  move,
  close,
}: {
  at: Anchor;
  what: Moved;
  view: PreviewProps;
  /** What the user knows a tab by. */
  nameOf: (tab: LayoutTab) => string;
  move: (move: Move) => void;
  close: () => void;
}) {
  const grid = useRef<HTMLTableElement>(null);
  const { layout, room } = view;
  // The same for as long as this is open, so that what is stored is what is shown.
  const [ids] = useState(newIds);
  const planOf = (to: Spot): Plan | undefined => {
    const plan = planFor(layout, { what, to, ids }, room);
    return typeof plan === "string" ? undefined : plan;
  };
  const { spots, refused } = spotsFor(layout, what, ids);
  // As for whoever drags: nobody gets a pane that is too small to read.
  const fit = spots.filter(planOf);
  const offered = (to: Spot) => fit.some((spot) => isSameSpot(spot, to));
  const from = "stack" in what ? what.stack : stackWith(layout, what.tab)?.id;

  const rows: Row[] = [];
  if ("tab" in what) {
    const step = (by: -1 | 1): Cell | undefined => {
      const to = stepInRow(layout, what.tab, by);
      const word = by < 0 ? "Earlier" : "Later";
      return (
        to && {
          to,
          label: `${word} in its row`,
          icon: (
            <Icon>
              <path d={by < 0 ? "M9.500 4 5.500 8l4 4" : "M6.500 4l4 4-4 4"} />
            </Icon>
          ),
        }
      );
    };
    rows.push({
      id: "row",
      head: "In its row",
      cells: [undefined, step(-1), step(1), undefined, undefined],
    });
  }
  const stacks = stacksOf(layout);
  const fronts = stacks.map(({ tabs, active }) =>
    tabs.find(({ id }) => id === active),
  );
  const pane = paneWords(fronts.map((front) => front && nameOf(front)));
  for (const [index, stack] of stacks.entries()) {
    const front = fronts[index];
    if (front === undefined) continue;
    const isOwn = stack.id === from;
    const which = isOwn ? undefined : pane[index];
    const name = isOwn
      ? "this pane"
      : [nameOf(front), which].filter(Boolean).join(" ");
    const more = stack.tabs.length - 1;
    const others = more > 0 && `and ${countOf(more, "other", "others")}`;
    const cell = (to: Spot, label: string, side?: Side) =>
      offered(to) ? { to, label, icon: <PartIcon side={side} /> } : undefined;
    rows.push({
      id: stack.id,
      head: isOwn ? (
        "This pane"
      ) : (
        <>
          <KindIcon kind={front.kind} />
          <span className="move-name">
            <bdi>{nameOf(front)}</bdi>
          </span>
          {(which || others) && (
            <span className="soft">
              {[which, others].filter(Boolean).join(", ")}
            </span>
          )}
        </>
      ),
      cells: [
        cell({ at: "middle", stack: stack.id }, `into the pane with ${name}`),
        ...SIDES.map((side) =>
          cell(
            { at: "edge", stack: stack.id, side },
            besideWords(side, name),
            side,
          ),
        ),
      ],
    });
  }
  if (stacks.length > 1)
    rows.push({
      id: "area",
      head: "The whole area",
      cells: [
        undefined,
        ...SIDES.map((side) => {
          const to: Spot = { at: "outside", side };
          const label = outsideWords(side);
          return offered(to)
            ? { to, label, icon: <PartIcon side={side} /> }
            : undefined;
        }),
      ],
    });
  const shown = rows.filter(({ cells }) => cells.some(Boolean));
  /** The one that the keyboard or the mouse is at. */
  const [aimed, setAimed] = useState<Cell>();
  const aim = aimed && { what, to: aimed.to };
  const tab = "tab" in what && tabsOf(layout).find(({ id }) => id === what.tab);

  useEffect(() => {
    const first = grid.current?.querySelector<HTMLElement>("button");
    (first ?? grid.current)?.focus();
  }, []);

  const popover = (
    <Popover
      at={at}
      role="dialog"
      label={"stack" in what ? "Move this pane to" : "Move this tab to"}
      close={close}
      onKeyDown={(event) => walk(event, grid.current)}
    >
      <div className="work-menu-head" aria-hidden="true">
        {tab ? (
          <>
            Move <KindIcon kind={tab.kind} /> <bdi>{nameOf(tab)}</bdi>
          </>
        ) : (
          "Move this pane"
        )}
      </div>
      <table ref={grid} className="work-move" tabIndex={-1}>
        <tbody>
          {shown.map(({ id, head, cells }) => (
            <tr key={id}>
              <th scope="row">
                <span className="move-head">{head}</span>
              </th>
              {cells.map((cell, column) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: the columns are fixed.
                <td key={column}>
                  {cell && (
                    <button
                      type="button"
                      className="move-spot"
                      data-column={column}
                      aria-label={capital(cell.label)}
                      onFocus={() => setAimed(cell)}
                      // The mouse and the keyboard are at one place together.
                      onPointerMove={({ currentTarget }) =>
                        currentTarget.focus()
                      }
                      onClick={({ currentTarget }) => {
                        hide(currentTarget);
                        move({ what, to: cell.to, ids });
                      }}
                    >
                      {cell.icon}
                    </button>
                  )}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {aimed && shown.length > 0 && (
        // A screen reader says it with the button.
        <p className="work-menu-note" aria-hidden="true">
          {capital(aimed.label)}
        </p>
      )}
      {fit.length < spots.length && (
        <p className="work-menu-note">
          {shown.length > 0 ? "Some places are" : "Every other place is"} left
          out, because a pane there would be too small to read.
        </p>
      )}
      {shown.length === 0 && spots.length === 0 && refused === undefined && (
        <p className="work-menu-note">
          There is nowhere else to go yet. Open another tab first.
        </p>
      )}
      {refused !== undefined && (
        <p className="work-menu-note">{explainCode(refused)}</p>
      )}
    </Popover>
  );
  return (
    <>
      <Preview {...view} move={aim} plan={aimed && planOf(aimed.to)} />
      {popover}
    </>
  );
}

/** The arrows go to the next one that is there in that direction. */
function walk(event: KeyboardEvent, grid: HTMLTableElement | null): void {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const all = [...(grid?.querySelectorAll<HTMLElement>("button") ?? [])];
  const now = all.indexOf(document.activeElement as HTMLElement);
  const here = all[now];
  let to: HTMLElement | undefined;
  if (event.key === "ArrowRight") to = all[now + 1];
  else if (event.key === "ArrowLeft") to = all[now - 1];
  else if (event.key === "Home") to = all[0];
  else if (event.key === "End") to = all.at(-1);
  else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const rows = [...(grid?.rows ?? [])];
    const row = here?.closest("tr");
    const at = row ? rows.indexOf(row) : -1;
    const next = rows[at + (event.key === "ArrowDown" ? 1 : -1)];
    to = nearest(next, Number(here?.dataset.column ?? 0));
  } else return;
  event.preventDefault();
  to?.focus();
}

function nearest(
  row: HTMLTableRowElement | undefined,
  column: number,
): HTMLElement | undefined {
  const away = (it: HTMLElement) =>
    Math.abs(Number(it.dataset.column) - column);
  return [...(row?.querySelectorAll<HTMLElement>("button") ?? [])].sort(
    (a, b) => away(a) - away(b),
  )[0];
}
