// What waits for the user, at the top of Home: how many there are, then each in
// the engine's order, with one of them open. The others are a line each, so that
// one look says what there is. Nothing here moves by itself, see data/drawn.ts.

import type { Inbox } from "@goober/protocol";
import { useEffect, useId, useRef, useState } from "react";
import { focusAfterOpening } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import type { DrawnItem } from "./data/drawn.ts";
import "./inbox.css";
import { OpenItem } from "./item.tsx";
import { gistOf, ProjectOf, What } from "./line.tsx";
import { Since, State, StateOfAll, useTime } from "./state.tsx";
import type { List } from "./view.ts";
import { GROUPS, headline, titleOf } from "./words.ts";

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
      {headline(now.count.open)}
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
  const isEmpty = items.length === 0;
  useEffect(() => {
    // The last one was answered, so there is no next one for the keyboard.
    if (isEmpty && turn > 0) focusAfterOpening(heading.current);
  }, [isEmpty, turn]);

  const open = items.find(({ item }) => item.id === list.opened);
  const few = items.filter((each, at) => at < FEW || each === open);
  const shown = isAll ? items : few;
  const rest = items.length - few.length;
  const groups = [...Map.groupBy(shown, ({ item }) => item.class)];
  return (
    <section
      className="home-waiting"
      aria-labelledby={id}
      data-tour-part="inbox"
    >
      <header className="waiting-top">
        <h2 id={id} ref={heading} tabIndex={-1}>
          {headline(now?.count.open ?? items.length)}
        </h2>
        {more.length > 0 && (
          <Button onClick={() => list.update(more[0])}>
            Show {more.length.toLocaleString("en")} new
          </Button>
        )}
      </header>
      {groups.map(([group, items]) => (
        <section key={group} aria-label={GROUPS[group]}>
          <p className="waiting-group" aria-hidden="true">
            {GROUPS[group]}
          </p>
          <ul>
            {items.map((each) => (
              <li key={each.item.id}>
                {each === open ? (
                  <OpenItem {...each} list={list} time={time} />
                ) : (
                  <Line {...each} time={time} open={list.open} />
                )}
              </li>
            ))}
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

/** One that isn't open. All of it is the button that opens it. */
function Line({
  item,
  isOver,
  time,
  open,
}: DrawnItem & { time: number; open: (id: string) => void }) {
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
      <What title={titleOf(item)} about={gistOf(item)} />
      <ProjectOf id={item.project_id} />
      {isOver ? (
        <span className="soft">over</span>
      ) : (
        <Since since={item.since} time={time} />
      )}
    </button>
  );
}
