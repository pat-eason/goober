// What waits for the user, at the top of Home: how many there are, then each in
// the engine's order, with one of them open. The others are a line each, so that
// one look says what there is. Nothing here moves by itself, see data/drawn.ts.

import type { Inbox } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { written } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { focusAfterOpening } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { DownIcon } from "../shell/icons.tsx";
import { HowMuch } from "./after-run.tsx";
import type { DrawnItem } from "./data/drawn.ts";
import { DismissAll } from "./dismiss.tsx";
import { GoOnWithAll } from "./go-on.tsx";
import "./inbox.css";
import { OpenItem } from "./item.tsx";
import { isSaid, ProjectOf, useGist, What } from "./line.tsx";
import { Since, State, StateOfAll, useTime } from "./state.tsx";
import { type Entry, entriesOf } from "./together.ts";
import type { List } from "./view.ts";
import { cutOffTogether, GROUPS, headline, tallyOf, titleOf } from "./words.ts";

/** So many lines at first. More of them would push everything else away. */
const FEW = 6;

export function Waiting({ list }: { list: List }) {
  const { drawn, isShown, now } = list;
  if (isShown) return <Items list={list} />;
  return drawn.more.length > 0 && now ? (
    <Came now={now} show={() => list.update(undefined)} />
  ) : null;
}

/**
 * Something has come in while Home was open without a list. The list would push
 * away what the user is at, so there is only this line until they want it.
 */
const Came = ({ now, show }: { now: Inbox; show: () => void }) => (
  <div className="waiting-came">
    <p>
      <StateOfAll of={now.items} />
      {headline(tallyOf(now.items, now.count.open))}
    </p>
    <Button onClick={show}>Show {now.count.open === 1 ? "it" : "them"}</Button>
  </div>
);

function Items({ list }: { list: List }) {
  const { drawn, now, turn } = list;
  const { items, more } = drawn;
  const heading = useRef<HTMLHeadingElement>(null);
  const id = useId();
  const time = useTime();
  const [isAll, setAll] = useState(false);
  // Which one stood by itself when the user wanted to see the others. It stays
  // where it is, so that nothing moves but what they opened.
  const [apart, setApart] = useState<{ alone: string | undefined }>();
  const isEmpty = items.length === 0;
  useEffect(() => {
    // The last one was answered, so there is no next one for the keyboard.
    if (isEmpty && turn > 0) focusAfterOpening(heading.current);
  }, [isEmpty, turn]);

  const open = items.find(({ item }) => item.id === list.opened);
  const [going, setGoing] = useState<ReadonlySet<string>>(new Set());
  const entries = entriesOf(items, apart ? apart.alone : open?.item.id, going);
  const ofThem = items
    .filter(
      ({ item, isOver }) =>
        item.kind === "run_cut_off" && (!isOver || going.has(item.id)),
    )
    .map(({ item }) => item);
  const hasOpen = ({ items }: Entry) =>
    open !== undefined && items.includes(open);
  const few = entries.filter((each, at) => at < FEW || hasOpen(each));
  const shown = isAll ? entries : few;
  const rest = entries.length - few.length;
  const groups = [...Map.groupBy(shown, ({ first }) => first.item.class)];
  const row = (each: DrawnItem) =>
    each === open ? (
      <OpenItem {...each} list={list} time={time} />
    ) : (
      <Line {...each} time={time} open={list.open} />
    );
  return (
    <section
      className="home-waiting"
      aria-labelledby={id}
      data-tour-part="inbox"
    >
      <header className="waiting-top">
        <h2 id={id} ref={heading} tabIndex={-1}>
          {headline(
            now
              ? tallyOf(now.items, now.count.open)
              : tallyOf(items.map(({ item }) => item)),
          )}
        </h2>
        {more.length > 0 && now && (
          <Button onClick={() => list.update(more[0])}>
            {/* It can be more urgent than all that is in the list. */}
            <StateOfAll of={now.items.filter(({ id }) => more.includes(id))} />
            Show {more.length.toLocaleString("en")} new
          </Button>
        )}
      </header>
      {groups.map(([group, entries]) => (
        <section key={group} aria-label={GROUPS[group]}>
          <p className="waiting-group" aria-hidden="true">
            {GROUPS[group]}
          </p>
          <ul>
            {entries.map((entry) =>
              entry.items.length > 1 ? (
                <li key="cut off">
                  <Together
                    {...entry}
                    isApart={apart !== undefined}
                    isOpen={hasOpen(entry)}
                    turn={() =>
                      setApart(apart ? undefined : { alone: open?.item.id })
                    }
                    more={
                      <>
                        {apart !== undefined && going.size === 0 && (
                          <DismissAll items={ofThem} list={list} />
                        )}
                        <GoOnWithAll
                          items={ofThem}
                          list={list}
                          going={going}
                          setGoing={setGoing}
                        />
                      </>
                    }
                  >
                    {row}
                  </Together>
                </li>
              ) : (
                <li key={entry.first.item.id}>{row(entry.first)}</li>
              ),
            )}
          </ul>
        </section>
      ))}
      {rest > 0 && (
        <Button
          weight="quiet"
          aria-expanded={isAll}
          onClick={() => setAll(!isAll)}
        >
          {isAll ? "Show fewer" : `Show ${rest.toLocaleString("en")} more`}
        </Button>
      )}
    </section>
  );
}

/**
 * What a restart leaves: every tool that was at work has ended, and each would be
 * a line that says the same. They are one line until the user wants to see them,
 * and each still has its own answer.
 */
function Together({
  items,
  isMore,
  isApart,
  isOpen,
  turn,
  more,
  children,
}: Entry & {
  isApart: boolean;
  /** One of them is open. */
  isOpen: boolean;
  turn: () => void;
  /** What can be done with all of them, beside the line. */
  more: ReactNode;
  children: (each: DrawnItem) => ReactNode;
}) {
  const projects = useAll("projects");
  const names = items.flatMap(({ item }) => {
    const project = projects.get(item.project_id ?? "");
    return project === undefined ? [] : written(project.name);
  });
  const says = (
    <>
      <span className="waiting-state" aria-hidden="true" />
      <What
        title={cutOffTogether(items.length, isMore)}
        about={isApart ? "" : [...new Set(names)].join(", ")}
      />
    </>
  );
  return (
    <>
      <div className="waiting-together">
        {isOpen ? (
          // It can't fold up over the one that is open.
          <p className="waiting-line">{says}</p>
        ) : (
          <button
            type="button"
            className="waiting-line"
            aria-expanded={isApart}
            onClick={turn}
          >
            {says}
            <DownIcon />
          </button>
        )}
        {more}
      </div>
      {isApart && (
        <ul className="waiting-apart">
          {items.map((each) => (
            <li key={each.item.id}>{children(each)}</li>
          ))}
        </ul>
      )}
    </>
  );
}

/** One that isn't open. All of it is the button that opens it. */
function Line({
  item,
  isOver,
  time,
  open,
}: DrawnItem & { time: number; open: (id: string) => void }) {
  const gist = useGist(item);
  return (
    <button
      type="button"
      className="waiting-line"
      data-item={item.id}
      data-kind={item.kind}
      data-over={isOver || undefined}
      aria-expanded={false}
      onClick={() => open(item.id)}
    >
      <State item={item} isOver={isOver} />
      {/* The same can have happened in several, so that comes second. */}
      <ProjectOf id={item.project_id} />
      <What
        title={titleOf(item)}
        about={gist}
        isQuestion={"decision" in item.detail}
        isSaid={isSaid(item)}
      />
      {item.kind === "run_finished" && !isOver && <HowMuch item={item} />}
      {isOver ? (
        <span className="soft">over</span>
      ) : (
        <Since since={item.since} time={time} />
      )}
    </button>
  );
}
