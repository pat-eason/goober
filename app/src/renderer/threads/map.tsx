// The map of a session, at the top of each thread tab: its main line and every
// thread, each below the one that it branched from. It is how to see where one
// is, and how to go elsewhere. A line leads from the thread that the tab shows to
// what is said in it, right below.

import type { Session } from "@goober/protocol";
import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { SessionName } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { DownIcon, MoreIcon, WaitingDot } from "../shell/icons.tsx";
import { type Anchor, anchorOf, Menu } from "../workarea/menu.tsx";
import { type Doing, MAIN } from "./data/threads.ts";
import {
  countOf,
  isOver,
  type Row,
  rowsOf,
  type Threads,
} from "./data/tree.ts";
import { nameOfThread, stateOf, ThreadName } from "./names.tsx";
import { openApart, toLine } from "./open.ts";

/** Further down they no longer step in, and each row says its level. */
const MOST_STEPS = 4;

/** Where the map isn't seen: that something in another line waits for the user. */
export function Asking({
  doing,
  but,
}: {
  doing: ReadonlyMap<string, Doing> | undefined;
  /** The line that is on display, which says it itself. */
  but: string;
}) {
  const asks = [...(doing ?? [])].some(
    ([id, each]) => each === "asking" && id !== but,
  );
  if (!asks) return null;
  return (
    <span className="map-state" data-doing="asking">
      <WaitingDot />
      {stateOf(undefined, "asking")}
    </span>
  );
}

/** How far down the map of a session was. Of this window alone. */
const scrolled = new Map<string, number>();
/** Whether the user wants to see the map of a session. The same. */
const wanted = new Map<string, boolean>();

export function ThreadMap({
  session,
  threads,
  doing,
  at,
  isLow,
  path,
}: {
  session: Session;
  threads: Threads;
  doing: ReadonlyMap<string, Doing>;
  /** The thread that this tab shows. */
  at: string;
  /** There is little room below it, so it is only open when the user says so. */
  isLow: boolean;
  /** Says where this thread is while the map doesn't. */
  path: ReactNode;
}) {
  const label = useId();
  const tree = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ thread: string; at: Anchor }>();
  const [chosen, setChosen] = useState(() => wanted.get(session.id));
  const isOpen = chosen ?? !isLow;
  const rows = rowsOf(threads);
  const { all, open } = countOf(threads);

  // With many threads the one that is shown can be out of sight.
  // biome-ignore lint/correctness/useExhaustiveDependencies: whenever it is another one.
  useLayoutEffect(() => {
    const it = tree.current;
    if (it === null) return;
    it.scrollTop = scrolled.get(session.id) ?? 0;
    it.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
  }, [at, isOpen]);

  const head = (
    <h2 id={label}>
      <button
        type="button"
        aria-expanded={isOpen}
        title={isOpen ? "Hide the map" : "Show the map"}
        onClick={() => {
          wanted.set(session.id, !isOpen);
          setChosen(!isOpen);
        }}
      >
        <DownIcon />
        <span>
          {all === 1 ? "1 thread" : `${all} threads`}
          <span className="soft">, {open} open</span>
        </span>
        {!isOpen && <Asking doing={doing} but={at} />}
      </button>
    </h2>
  );
  if (!isOpen)
    return (
      <div className="thread-map" data-closed="">
        {head}
        {path}
      </div>
    );
  const asked = menu && threads.get(menu.thread);
  const here = threads.get(at);
  return (
    <nav
      className="thread-map"
      // Two threads can stand side by side, each below a map.
      aria-label={
        here ? `Threads, at ${nameOfThread(threads, here)}` : "Threads"
      }
    >
      {head}
      <div
        ref={tree}
        role="tree"
        aria-labelledby={label}
        onKeyDown={step}
        onScroll={({ currentTarget }) =>
          scrolled.set(session.id, currentTarget.scrollTop)
        }
      >
        <MapRow
          href={placeOf.thread(session.id)}
          go={toLine(session.id, undefined, at)}
          level={1}
          place={1}
          of={1}
          current={false}
          state={stateOf(undefined, doing.get(MAIN))}
          doing={doing.get(MAIN)}
          lanes={<Dot state="main" goesOn={rows.length > 0} />}
        >
          <SessionName of={session} />
        </MapRow>
        {rows.map((row) => {
          const { thread, level, place, of } = row;
          const { id, status } = thread;
          const now = isOver(status) ? undefined : doing.get(id);
          const state = stateOf(status, now);
          return (
            <MapRow
              key={id}
              href={placeOf.thread(session.id, id)}
              go={toLine(session.id, id, at)}
              more={
                // The one that is shown is in this tab.
                at === id ? undefined : (at) => setMenu({ thread: id, at })
              }
              level={level + 1}
              place={place}
              of={of}
              current={at === id}
              state={level > MOST_STEPS ? `Level ${level}, ${state}` : state}
              doing={now}
              over={isOver(status)}
              lanes={<Lanes row={row} hasChildren={hasChildren(threads, id)} />}
            >
              <ThreadName threads={threads} thread={thread} />
            </MapRow>
          );
        })}
      </div>
      {menu && asked && (
        <Menu
          key={menu.thread}
          at={menu.at}
          label={`What to do with ${nameOfThread(threads, asked)}`}
          groups={[
            {
              items: [
                {
                  id: "apart",
                  name: "Open in its own tab",
                  aside: "⌘ click",
                  run: () => openApart(session.id, asked.id, at),
                },
              ],
            },
          ]}
          close={() => setMenu(undefined)}
        />
      )}
    </nav>
  );
}

const hasChildren = (threads: Threads, id: string): boolean =>
  [...threads.values()].some(({ parent_thread_id }) => parent_thread_id === id);

function MapRow({
  href,
  go,
  more,
  level,
  place,
  of,
  current,
  state,
  doing,
  over = false,
  lanes,
  children,
}: {
  href: string;
  go: (event: MouseEvent) => void;
  /** Opens what else can be done with it. */
  more?: ((at: Anchor) => void) | undefined;
  level: number;
  place: number;
  of: number;
  current: boolean;
  state: string;
  doing: Doing | undefined;
  over?: boolean;
  lanes: ReactNode;
  children: ReactNode;
}) {
  const row = (
    <a
      className="map-row"
      role="treeitem"
      href={href}
      onClick={go}
      onContextMenu={(event) => {
        event.preventDefault();
        more?.(anchorOf(event.currentTarget));
      }}
      aria-level={level}
      aria-posinset={place}
      aria-setsize={of}
      aria-selected={current}
      aria-current={current ? "page" : undefined}
      data-over={over || undefined}
      // One stop for all of them. The arrows lead from one to the next.
      tabIndex={current ? 0 : -1}
    >
      {lanes}
      {children}
      <span className="map-state" data-doing={doing}>
        <span className="unseen">, </span>
        {doing === "asking" && <WaitingDot />}
        {state}
      </span>
    </a>
  );
  return (
    <div className="map-line" role="none">
      {row}
      {/* For the mouse. The keyboard has Command and Return, and a tree can have
          nothing but its rows in it. */}
      {more && (
        <button
          type="button"
          className="map-more"
          tabIndex={-1}
          aria-hidden="true"
          title="More for this thread"
          onClick={({ currentTarget }) => more(anchorOf(currentTarget))}
        >
          <MoreIcon />
        </button>
      )}
    </div>
  );
}

type Look = "main" | "open" | "parked" | "over";

/** The lines of the rows around it that go past this one, and its own stop. */
function Lanes({
  row: { thread, level, goesOn },
  hasChildren,
}: {
  row: Row;
  hasChildren: boolean;
}) {
  const { status } = thread;
  const look = isOver(status) ? "over" : status === "open" ? "open" : "parked";
  const steps = Math.min(level, MOST_STEPS);
  return (
    <>
      {Array.from({ length: steps }, (_, lane) => {
        const isLast = lane === steps - 1;
        // Below the last step, all that go on share one lane.
        const passes = isLast
          ? goesOn.slice(lane).some(Boolean) ||
            (hasChildren && level >= MOST_STEPS)
          : goesOn[lane] === true;
        return (
          <span
            // biome-ignore lint/suspicious/noArrayIndexKey: a place in the row.
            key={lane}
            className="lane"
            aria-hidden="true"
            data-passes={passes || undefined}
            data-turns={isLast ? look : undefined}
            style={{ "--lane": lane } as CSSProperties}
          />
        );
      })}
      <Dot state={look} goesOn={hasChildren && level < MOST_STEPS} />
    </>
  );
}

const Dot = ({ state, goesOn }: { state: Look; goesOn: boolean }) => (
  <span
    className="map-dot"
    aria-hidden="true"
    data-look={state}
    data-goes-on={goesOn || undefined}
  />
);

/**
 * The keys of a tree. All of it is always open, so left leads to the parent and
 * right to the first child.
 */
function step(event: KeyboardEvent<HTMLElement>): void {
  const { key, currentTarget, altKey, ctrlKey, metaKey } = event;
  if (metaKey && key === "Enter") {
    event.preventDefault();
    document.activeElement?.dispatchEvent(
      new window.MouseEvent("click", {
        bubbles: true,
        cancelable: true,
        metaKey,
      }),
    );
  }
  if (altKey || ctrlKey || metaKey) return;
  const rows = [
    ...currentTarget.querySelectorAll<HTMLElement>("[role=treeitem]"),
  ];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  const level = (row: HTMLElement | undefined) =>
    Number(row?.getAttribute("aria-level") ?? 0);
  const here = level(rows[at]);
  let next: HTMLElement | undefined;
  switch (key) {
    case "ArrowDown":
      next = rows[at + 1];
      break;
    case "ArrowUp":
      next = rows[at - 1];
      break;
    case "Home":
      next = rows[0];
      break;
    case "End":
      next = rows.at(-1);
      break;
    case "ArrowLeft":
      next = rows.slice(0, at).findLast((row) => level(row) < here);
      break;
    case "ArrowRight":
      if (level(rows[at + 1]) > here) next = rows[at + 1];
      break;
    case " ":
      rows[at]?.click();
      break;
    default:
      return;
  }
  event.preventDefault();
  next?.focus();
}
