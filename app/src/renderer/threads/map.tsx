// The map of a session: its main line and every thread, each below the one that
// it branched from. It is how to see where one is, and how to go elsewhere.

import type { Session } from "@goober/protocol";
import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
} from "react";
import { Name } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { type Doing, MAIN } from "./data/threads.ts";
import {
  countOf,
  isOver,
  type Row,
  rowsOf,
  type Threads,
} from "./data/tree.ts";
import { stateOf, ThreadName } from "./names.tsx";

/** Further down they no longer step in, and each row says its level. */
const MOST_STEPS = 4;

export function ThreadMap({
  session,
  threads,
  doing,
  at,
}: {
  session: Session;
  threads: Threads;
  doing: ReadonlyMap<string, Doing>;
  /** The thread that is open. Undefined is the main line. */
  at: string | undefined;
}) {
  const label = useId();
  const tree = useRef<HTMLDivElement>(null);
  const rows = rowsOf(threads);
  const { all, open } = countOf(threads);

  // With many threads the one that is open can be out of sight.
  // biome-ignore lint/correctness/useExhaustiveDependencies: whenever it is another one.
  useEffect(() => {
    tree.current
      ?.querySelector("[aria-current]")
      ?.scrollIntoView({ block: "nearest" });
  }, [at]);

  return (
    <nav className="thread-map" aria-labelledby={label}>
      <h2 id={label}>
        {all === 1 ? "1 thread" : `${all} threads`}
        <span className="soft">, {open} open</span>
      </h2>
      <div
        ref={tree}
        role="tree"
        aria-labelledby={label}
        onKeyDown={(event) => step(event)}
      >
        <MapRow
          href={placeOf.session(session.id)}
          level={1}
          place={1}
          of={1}
          current={at === undefined}
          state={stateOf(undefined, doing.get(MAIN))}
          doing={doing.get(MAIN)}
          lanes={<Dot state="main" goesOn={rows.length > 0} />}
        >
          <Name of={session.title} none="Untitled session" />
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
    </nav>
  );
}

const hasChildren = (threads: Threads, id: string): boolean =>
  [...threads.values()].some(({ parent_thread_id }) => parent_thread_id === id);

function MapRow({
  href,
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
  return (
    <a
      className="map-row"
      role="treeitem"
      href={href}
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
        {doing === "asking" && (
          <span className="bar-waiting" aria-hidden="true" />
        )}
        {state}
      </span>
    </a>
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
