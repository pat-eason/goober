// What isn't in the number, at the end of Home: what the user has put off, and
// what is good to know. Neither asks for anything, so nothing here is amber.

import type { InboxItem, InboxNews } from "@goober/protocol";
import { type ReactNode, useId, useState } from "react";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { takeBack, useInbox } from "./data/inbox.ts";
import { useNews } from "./data/news.ts";
import "./inbox.css";
import { useTitleOfRun } from "../workarea/kinds/coding-run.tsx";
import { backAt } from "./later.ts";
import { isSaid, ProjectOf, useGist, What } from "./line.tsx";
import { wayToNews } from "./places.ts";
import { Since, useTime } from "./state.tsx";
import { showAgain } from "./view.ts";
import { NOT_COUNTED, titleOf } from "./words.ts";

/** So many of each at first. */
const FEW = 3;

export function NotCounted() {
  const later = useInbox()?.later ?? [];
  const news = useNews();
  // Without anything to show there is no clock that runs for it either.
  if (later.length + news.length === 0) return null;
  return <Parts later={later} news={news} />;
}

function Parts({
  later,
  news,
}: {
  later: readonly InboxItem[];
  news: readonly InboxNews[];
}) {
  const time = useTime();
  return (
    <>
      <Part title="Later" note={NOT_COUNTED.later}>
        {later.map((item) => (
          <PutOff key={item.id} item={item} time={time} />
        ))}
      </Part>
      <Part title="News" note={NOT_COUNTED.news}>
        {news.map((each) => (
          <NewsLine key={each.id} news={each} time={time} />
        ))}
      </Part>
    </>
  );
}

/** Nothing at all without a row. */
function Part({
  title,
  note,
  children: rows,
}: {
  title: string;
  note: string;
  children: readonly ReactNode[];
}) {
  const id = useId();
  const [isAll, setAll] = useState(false);
  if (rows.length === 0) return null;
  // A single one takes no more room than the button for it would.
  const few = rows.length === FEW + 1 ? rows.length : FEW;
  const rest = rows.length - few;
  return (
    <section className="home-kept" aria-labelledby={id}>
      <header>
        <h2 className="kept-title" id={id}>
          {title}
        </h2>
        <p className="soft">{note}</p>
      </header>
      <ul>{isAll ? rows : rows.slice(0, few)}</ul>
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

function PutOff({ item, time }: { item: InboxItem; time: number }) {
  const id = useId();
  const gist = useGist(item);
  const { busy, problem, run } = useAction("Not brought back.");
  return (
    <li>
      <div className="kept-line" data-put-off={item.id}>
        <span id={id} className="kept-text">
          <What
            title={titleOf(item)}
            about={gist}
            isQuestion={"decision" in item.detail}
            isSaid={isSaid(item)}
          />
          <ProjectOf id={item.project_id} />
          <span className="soft kept-when">
            {backAt(item.later?.until ?? null, time)}
          </span>
        </span>
        <Button
          weight="quiet"
          busy={busy}
          aria-describedby={id}
          onClick={() =>
            void run(async () => {
              // If it has changed since, it is back by itself.
              await takeBack(item);
              showAgain(item.id);
            })
          }
        >
          Bring it back
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </li>
  );
}

function NewsLine({ news, time }: { news: InboxNews; time: number }) {
  const { names, about, at, project_id } = news;
  const { busy, problem, run } = useAction();
  const go = wayToNews(news);
  // Often a project has the name of its only session, and that comes behind it.
  const session = names.session === names.project ? null : names.session;
  const work = useTitleOfRun(about.run_id);
  const what = (
    <>
      <What
        title={titleOf(news)}
        about={names.thread ?? work ?? session ?? ""}
      />
      <ProjectOf id={project_id} />
      <Since since={at} time={time} />
    </>
  );
  return (
    <li>
      {go === undefined ? (
        <div className="kept-line">{what}</div>
      ) : (
        <button
          type="button"
          className="kept-line"
          aria-disabled={busy || undefined}
          onClick={() => void run(go)}
        >
          {what}
        </button>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </li>
  );
}
