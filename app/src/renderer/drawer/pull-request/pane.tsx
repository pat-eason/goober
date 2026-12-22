// The pull request of the branch in the folder, and its checks. The first line says
// how it is, what follows says why, and nothing here changes anything at GitHub.

import type { PrProblem, PrRead, PullRequest } from "@goober/protocol";
import type { KeyboardEvent, ReactNode } from "react";
import { marked } from "../../identifiers/names.tsx";
import { explain } from "../../nav/data/problems.ts";
import { Button, Problem, useAction } from "../../settings/parts/parts.tsx";
import { Nothing } from "../notes.tsx";
import { type PartProps, registerDrawerPart } from "../parts.ts";
import { Checks } from "./checks.tsx";
import { usePullRequest } from "./data/open.ts";
import type { Known } from "./data/status.ts";
import { setPullRequestStatus } from "./data/switch.ts";
import { type Reading, readingOf, useNow } from "./glance.ts";
import { Host, Out, WayQuestion } from "./link.tsx";
import { Mark, type MarkName, PullRequestIcon } from "./marks.tsx";
import { isUnusual, saidOf, wayTo } from "./way.ts";
import {
  ASKS,
  agoWords,
  asOf,
  firstLine,
  isOfAnotherCommit,
  outcomeOf,
  PULL_REQUEST,
  shortened,
  stateWords,
} from "./words.ts";
import "./pull-request.css";

function Pane({ folder, project }: PartProps) {
  const [known, status] = usePullRequest(folder.id, true);
  const now = useNow();
  const { status: answer, problem } = known;
  const again = () => void status.lookAgain();
  if (answer === undefined)
    return problem === undefined ? null : (
      <div className="drawer-note" role="status">
        <p>{explain(problem)}</p>
        <Button onClick={() => status.askAgain()}>Try again</Button>
      </div>
    );
  if (answer.state === "off")
    return (
      <Notice
        notice={answer.notice}
        project={project}
        done={() => status.askAgain()}
      />
    );
  if (answer.state === "problem")
    return (
      <CannotSay problem={answer.problem}>
        {answer.asked && (
          <LookAgain known={known}>
            {(props) => <Button {...props} onClick={again} />}
          </LookAgain>
        )}
      </CannotSay>
    );
  const reading = readingOf(known, now);
  if (reading === undefined)
    return (
      <Nothing title="Looking for the pull request…">
        <p>This can take up to a minute.</p>
      </Nothing>
    );
  return (
    <WayQuestion>
      <Read reading={reading} known={known} now={now} />
      <p className="drawer-foot pr-foot">
        <span>Read {agoWords(reading.read.freshness.read_at, now)}</span>
        <LookAgain known={known}>
          {(props) => (
            <button
              type="button"
              className="drawer-link"
              {...props}
              onClick={again}
            />
          )}
        </LookAgain>
      </p>
    </WayQuestion>
  );
}

// Before anything is asked ---------------------------------------------------------

function Notice({
  notice,
  project,
  done,
}: {
  notice: string;
  project: string;
  done: () => void;
}) {
  const { busy, problem, run } = useAction("Not turned on.");
  const turnOn = () =>
    run(async () => {
      await setPullRequestStatus(project, true);
      done();
    });
  return (
    <div className="drawer-nothing">
      <p className="drawer-nothing-title">
        See your pull request and its checks here
      </p>
      <p>{marked(notice)}</p>
      <p>{ASKS.often}</p>
      <Button weight="main" busy={busy} onClick={() => void turnOn()}>
        Turn on for this project
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <p className="pr-small">You can turn it off in the project's settings.</p>
    </div>
  );
}

/** With these there is nothing wrong. There is just nothing to look for. */
const NOWHERE = ["no_branch", "no_remote", "remote_not_github"];

/** Goober starts no program for it, so what helps is there to be read. */
function CannotSay({
  problem: { code, message },
  children,
}: {
  problem: PrProblem;
  /** What can be done about it here. */
  children: ReactNode;
}) {
  const isNowhere = NOWHERE.includes(code);
  return (
    <div className="pr-top pr-cannot">
      <p className="pr-sentence" role="status">
        <Mark of={isNowhere ? "none" : "unknown"} />
        <strong>
          {isNowhere
            ? "No pull request to look for"
            : "Goober can't see the pull request"}
        </strong>
      </p>
      <p>{message}</p>
      {code === "gh_not_found" && <p>You can get it at cli.github.com.</p>}
      {children}
    </div>
  );
}

// What was read --------------------------------------------------------------------

function Read({
  reading: { read, isFresh, isSure },
  known,
  now,
}: {
  reading: Reading;
  known: Known;
  now: number;
}) {
  const { pull_request, checks, freshness } = read;
  const asOfWords = `As of ${asOf(freshness.read_at, now)}`;
  return (
    <section
      className="pr"
      onKeyDown={onArrow}
      aria-label={[
        firstLine(read),
        !isFresh && asOfWords,
        pull_request && `Pull request ${pull_request.number}`,
      ]
        .filter(Boolean)
        .join(". ")}
      data-sure={isSure || undefined}
    >
      <div className="pr-top">
        <p className="pr-sentence" role="status">
          <Mark of={isFresh ? outcomeOf(read) : "old"} />
          <strong>{firstLine(read)}</strong>
        </p>
        {!isFresh && (
          <div className="pr-why">
            {whyOld(read, known, asOfWords, now).map((why) => (
              <p key={why}>{why}</p>
            ))}
          </div>
        )}
        {pull_request && <Holds of={pull_request} />}
      </div>
      {pull_request && <About of={pull_request} />}
      {read.notes.length > 0 && (
        <div className="pr-notes">
          {pull_request === null && (
            <p>When you or an agent opens one, it shows up here.</p>
          )}
          {read.notes.map((note) => (
            <p key={note}>{marked(note)}</p>
          ))}
        </div>
      )}
      {checks && <Checks checks={checks} at={isFresh ? now : checks.read_at} />}
    </section>
  );
}

/**
 * Up and down through everything that can be opened, as in the other lists. Where
 * there is no more of that they scroll, as they do everywhere.
 */
function onArrow(event: KeyboardEvent<HTMLElement>): void {
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const { activeElement } = document;
  const all = [
    ...event.currentTarget.querySelectorAll<HTMLElement>("a, button"),
  ];
  const at = all.findIndex((it) => it === activeElement);
  const ways: Record<string, HTMLElement | undefined> = {
    ArrowUp: all[at - 1],
    ArrowDown: all[at + 1],
    Home: all[0],
    End: all.at(-1),
  };
  const to = ways[event.key];
  if (at < 0 || to === undefined || to === activeElement) return;
  event.preventDefault();
  to.focus();
}

/** Everything that speaks against taking it for the state of things. */
function whyOld(
  read: PrRead,
  { problem }: Known,
  asOf: string,
  now: number,
): string[] {
  const { note } = read.freshness;
  const why = [
    // It is as new as can be then, so the time explains nothing.
    ...(isOfAnotherCommit(read, now) ? [note, asOf] : [asOf]),
    problem === undefined ? undefined : explain(problem),
    read.problem?.message,
    read.checks_problem?.message,
    note,
  ];
  return [...new Set(why)].filter((it) => typeof it === "string");
}

const HOLD_MARKS: Readonly<Record<string, MarkName>> = {
  "Has conflicts": "conflicts",
  "Changes requested": "changes",
  Approved: "approved",
};

/** What else GitHub says about merging it. It never says that it is ready. */
function Holds({ of: { holds, holds_unknown, state } }: { of: PullRequest }) {
  const isOpen = state === "open";
  if (holds.length === 0 && !(isOpen && holds_unknown)) return null;
  return (
    <ul className="pr-holds" aria-label="Merging">
      {holds.map((hold) => (
        <li key={hold}>
          <Mark of={HOLD_MARKS[hold] ?? "other"} />
          {hold}
        </li>
      ))}
      {isOpen && holds_unknown && (
        <li className="soft">
          <Mark of="unknown" />
          GitHub may have more to say about merging it
        </li>
      )}
    </ul>
  );
}

function About({ of }: { of: PullRequest }) {
  const title = marked(of.title);
  const way = wayTo(of.link);
  const inside = (
    <>
      <span className="pr-title-words" title={title}>
        <span className="pr-number">#{of.number}</span>{" "}
        <bdi>{shortened(title)}</bdi>
      </span>
      {way && (
        <>
          <span className="unseen">, {saidOf(way)}</span>
          <Host way={way} />
        </>
      )}
    </>
  );
  return (
    <div className="pr-about-it">
      {way ? (
        <Out way={way} className="pr-title">
          {inside}
        </Out>
      ) : (
        <p className="pr-title">{inside}</p>
      )}
      <p className="soft">
        {stateWords(of)} <bdi className="code">{marked(of.base)}</bdi>
        {way && isUnusual(way) && `, at ${way.host}`}
      </p>
    </div>
  );
}

/**
 * The one thing to do about how old it is. While that does nothing it keeps the
 * focus, and says why.
 */
function LookAgain({
  known: { isLooking, freeAt },
  children,
}: {
  known: Known;
  children: (props: {
    children: string;
    "aria-disabled": true | undefined;
  }) => ReactNode;
}) {
  const isEarly = freeAt !== undefined;
  return (
    <>
      {children({
        children: isLooking ? "Looking…" : "Look again",
        "aria-disabled": isLooking || isEarly || undefined,
      })}
      {isEarly && <span role="status">You can look again in a moment.</span>}
    </>
  );
}

registerDrawerPart({
  id: "pull_request",
  label: PULL_REQUEST,
  Icon: PullRequestIcon,
  Panel: Pane,
});
