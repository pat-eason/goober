// Beside the list: a little of the result that is chosen, enough to know whether
// it is the right one. It is read from the engine for this and kept only while
// the search is open.
//
// All of it was written by somebody. Links in it lead nowhere here and say where
// they would: whoever wants to follow one goes to the message first.

import type {
  Message,
  PreviewOf,
  Project,
  SearchPreview,
  Session,
  StoredText,
} from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Amount } from "../chat/cost.tsx";
import { Markdown } from "../chat/text/markdown.ts";
import { Links, Plain, Text } from "../chat/text/text.tsx";
import { Beginning } from "../files/beginning.tsx";
import { ago, onDay } from "../home/when.ts";
import { Avatar } from "../identifiers/marks.tsx";
import {
  FolderPath,
  isNamesake,
  marked,
  Name,
  plainName,
  plainSession,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { Button } from "../settings/parts/parts.tsx";
import { providerName } from "../settings/providers.ts";
import { call, useEngineStatus } from "../shell/engine.ts";
import { WaitingDot } from "../shell/icons.tsx";
import { Facts as PlanFacts } from "../workarea/plan/documents/facts.tsx";
import type { Known } from "./data/known.ts";
import { Latest } from "./data/latest.ts";
import { KINDS, type Row } from "./data/results.ts";
import { Searchable } from "./data/words.ts";
import { ownOf } from "./entries.ts";
import { hasPlace } from "./go.ts";
import { authorOf, By } from "./list.tsx";
import { Marked } from "./text.tsx";

/** What there is to read about a result, or why there is nothing. */
export type Read = { key: string } & (
  | { preview: SearchPreview }
  | { problem: string }
);

/** Longer than that, and the one before gives way to an empty place. */
const SLOW = 150;
/** As much of a long text. The place where it matches is in the list. */
const MOST_TEXT = 4_096;
/** Of what goes with something else. */
const SHORT_TEXT = 700;
const FEW = 6;

/**
 * Of the row that is chosen. Undefined while there is nothing to show for it.
 * What was read stays for as long as the search is open, so that going back to a
 * row shows it at once.
 */
export function useRead(row: Row | undefined): Read | undefined {
  const [read, setRead] = useState<ReadonlyMap<string, Read>>(new Map());
  const [shown, setShown] = useState<string>();
  const [latest] = useState(
    () =>
      new Latest<PreviewOf & { key: string }, SearchPreview>(
        async ({ kind, id }) =>
          (await call("search.preview", { kind, id })).value,
        ({ key }, outcome) => {
          const now: Read =
            "answer" in outcome
              ? { key, preview: outcome.answer }
              : { key, problem: explain(outcome.error) };
          setRead((before) => new Map(before).set(key, now));
        },
      ),
  );
  const connected = useEngineStatus().state === "connected";
  useEffect(() => {
    // What could not be read then can be now.
    if (connected)
      setRead(
        (before) => new Map([...before].filter(([, it]) => "preview" in it)),
      );
  }, [connected]);
  const [key, kind, id] =
    row && "hit" in row ? [row.key, row.kind, row.hit.id] : [];
  const isKnown = key !== undefined && read.has(key);
  useEffect(() => {
    if (key === undefined || isKnown) {
      latest.forget();
      setShown(key);
      return;
    }
    if (kind && id) latest.ask({ key, kind, id });
    // The one before stays until then, or the place would flash at each key.
    const timer = setTimeout(() => setShown(key), SLOW);
    return () => clearTimeout(timer);
  }, [key, kind, id, isKnown, latest]);
  useEffect(() => () => latest.forget(), [latest]);
  return read.get(shown ?? "");
}

export function Preview({
  row,
  read,
  words,
  known,
  now,
  does,
  open,
  inSettings,
}: {
  row: Row;
  read: Read | undefined;
  words: readonly string[];
  known: Known;
  now: number;
  /** What the button says, which is what Return does. */
  does: string | undefined;
  open: () => void;
  /** For a switch, which Return turns on or off. */
  inSettings: () => void;
}) {
  if (!("hit" in row))
    return (
      <>
        <div className="search-read" key={row.key}>
          <Own row={row} />
        </div>
        {ownOf(row)?.flip ? (
          <Button onClick={inSettings}>Open in Settings</Button>
        ) : (
          <Button weight="main" onClick={open}>
            {does}
          </Button>
        )}
      </>
    );
  return (
    <>
      <div className="search-read" key={read?.key ?? row.key}>
        {read === undefined && row.name && (
          <h2>
            <Marked of={{ ...row.name, marks: [] }} />
          </h2>
        )}
        {read && "problem" in read && <p className="note">{read.problem}</p>}
        {read && "preview" in read && (
          <Links value={false}>
            <Thing of={read.preview} words={words} known={known} now={now} />
          </Links>
        )}
      </div>
      <Button weight="main" onClick={open}>
        {does}
      </Button>
    </>
  );
}

/** Something of the app itself. */
function Own({ row }: { row: Exclude<Row, { hit: unknown }> }) {
  switch (row.kind) {
    case "more": {
      const { label = "" } = KINDS.find(({ id }) => id === row.of) ?? {};
      return (
        <>
          <h2>{label}</h2>
          <p>
            {row.total.toLocaleString("en")} of them have these words. Tab shows
            one kind at a time as well.
          </p>
        </>
      );
    }
    case "inside":
      return (
        <>
          <h2>Find in files</h2>
          <p>
            Lists every line that has this text in the files of{" "}
            <Name of={row.in.project.name} />, beside your session.
          </p>
        </>
      );
    case "start":
      return (
        <>
          <h2>New session</h2>
          <p>
            Your words go into the message box, and you choose who answers.
            Nothing is sent before you press Start there.
          </p>
        </>
      );
    case "assistant":
      return (
        <>
          <h2>Ask {row.asked.name}</h2>
          <p>
            Search itself stays on this Mac. This sends your words to{" "}
            {row.asked.provider}.
          </p>
        </>
      );
    default: {
      const own = ownOf(row);
      if (own === undefined) return null;
      return (
        <>
          <h2>{own.label.text}</h2>
          {row.kind === "setting" && <p className="note">{row.about.text}</p>}
          {own.itself ?? <p>{own.says}</p>}
        </>
      );
    }
  }
}

function Thing({
  of,
  words,
  known,
  now,
}: {
  of: SearchPreview;
  words: readonly string[];
  known: Known;
  now: number;
}) {
  switch (of.kind) {
    case "session": {
      const { session, burst, last_message, usage } = of;
      return (
        <>
          <h2>
            <SessionName of={session} />
          </h2>
          <Where session={session} known={known} />
          <Doing burst={burst} />
          {last_message ? (
            <Said message={last_message} known={known} now={now} short />
          ) : (
            <p className="note">Nothing has been said here yet.</p>
          )}
          <Facts>
            <Fact name="Agents">
              <Agents ids={session.agents} known={known} />
            </Fact>
            <Fact name="Began">{onDay(session.created_at, now)}</Fact>
            {usage.cost_micro_usd > 0 && (
              <Fact name="Cost so far">
                <Amount micro={usage.cost_micro_usd} />
              </Fact>
            )}
          </Facts>
        </>
      );
    }
    case "thread": {
      const { thread, session, burst, last_message } = of;
      return (
        <>
          <h2>
            <SessionName of={thread} none="Thread" />
          </h2>
          <p className="note">
            Thread in {plainSession(session)}
            <InProject session={session} known={known} />
          </p>
          <Doing burst={burst} />
          {last_message ? (
            <Said message={last_message} known={known} now={now} short />
          ) : (
            <p className="note">Nothing has been said in this thread yet.</p>
          )}
        </>
      );
    }
    case "message": {
      const { message, session, thread } = of;
      return (
        <>
          <h2>
            <SessionName of={session} />
          </h2>
          <p className="note">
            {thread && <>{plainSession(thread, "A thread")}, in this session</>}
            {!thread && "Session"}
            <InProject session={session} known={known} />
          </p>
          <Said message={message} known={known} now={now} words={words} />
        </>
      );
    }
    case "project": {
      const { project, sessions, more } = of;
      const { path, branch } = project.workspace;
      return (
        <>
          <h2>
            <Name of={project.name} />
          </h2>
          <p className="note">
            Project in {plainName(known.channels.get(project.channel_id)?.name)}
          </p>
          <Purpose of={project.purpose} />
          <Facts>
            {branch && (
              <Fact name="Branch">
                <bdi className="code">{marked(written(branch))}</bdi>
              </Fact>
            )}
            <Fact name="Folder">
              <FolderPath of={path} />
            </Fact>
          </Facts>
          <Inside
            title="Newest sessions"
            none="No sessions yet."
            more={more || sessions.length > FEW}
          >
            {sessions.slice(0, FEW).map((session) => (
              <li key={session.id}>
                <SessionName of={session} />
              </li>
            ))}
          </Inside>
        </>
      );
    }
    case "channel": {
      const { channel, projects, more } = of;
      return (
        <>
          <h2>
            <Name of={channel.name} />
          </h2>
          <p className="note">Channel</p>
          <Purpose of={channel.purpose} />
          <Facts>
            <Fact name="Agents">
              <Agents ids={channel.agents} known={known} />
            </Fact>
          </Facts>
          <Inside
            title="Projects"
            none="No projects yet."
            more={more || projects.length > FEW}
          >
            {projects.slice(0, FEW).map((project: Project) => (
              <li key={project.id}>
                <Name of={project.name} />
              </li>
            ))}
          </Inside>
        </>
      );
    }
    case "agent": {
      const { agent, persona } = of.agent;
      const { replies, cost_micro_usd } = of.today;
      return (
        <>
          <h2>
            <Name of={agent.name} />
          </h2>
          <p className="note">
            Agent <bdi>@{written(agent.handle)}</bdi>
          </p>
          <Purpose of={persona} />
          <Facts>
            <Fact name="Model">
              <span className="code">
                <Plain>{agent.model}</Plain>
              </span>{" "}
              from {providerName(agent.provider)}
            </Fact>
            <Fact name="Today">
              {replies === 0
                ? "No replies"
                : `${replies} ${replies === 1 ? "reply" : "replies"}`}
              {cost_micro_usd > 0 && (
                <>
                  , <Amount micro={cost_micro_usd} />
                </>
              )}
            </Fact>
          </Facts>
        </>
      );
    }
    case "plan_document": {
      const { document, text, more, session } = of;
      return (
        <>
          <h2>
            <Name of={document.title} />
          </h2>
          <p className="note">
            Plan{session && ` in ${plainSession(session)}`}
            {session && <InProject session={session} known={known} />}
          </p>
          <PlanFacts of={document} />
          <Written text={text} words={words} />
          {more && <p className="note">The rest is in the plan.</p>}
        </>
      );
    }
    case "file":
      return (
        <>
          <h2>
            <bdi>{marked(of.name)}</bdi>
          </h2>
          <p className="note">File in {plainName(of.project.name)}</p>
          <p>
            <bdi className="code path">{marked(of.path)}</bdi>
          </p>
          {!hasPlace({ project_id: of.project.id }) && (
            <p className="note">
              No session is open in this project, so this opens the project.
            </p>
          )}
          <Beginning folder={of.workspace_id} path={of.path} />
        </>
      );
  }
}

/** Not when that has the same name, which is there already. */
const InProject = ({ session, known }: { session: Session; known: Known }) => {
  const project = known.projects.get(session.project_id);
  return (
    project &&
    !isNamesake(session, project) && <> in {plainName(project.name)}</>
  );
};

const Where = ({ session, known }: { session: Session; known: Known }) => (
  <p className="note">
    {session.state === "open" ? "Session" : `Session, ${session.state},`}
    <InProject session={session} known={known} />
  </p>
);

function Doing({
  burst,
}: {
  burst: Extract<SearchPreview, { kind: "session" }>["burst"];
}) {
  if (burst?.state === "waiting")
    return (
      <p className="search-doing">
        <WaitingDot /> It waits for your answer.
      </p>
    );
  if (burst?.state === "running")
    return <p className="search-doing">An agent is writing.</p>;
  return null;
}

function Purpose({ of }: { of: StoredText | null }) {
  const text = written(of).trim();
  if (text === "") return null;
  return (
    <p className="search-purpose" dir="auto">
      <Plain>{cut(text, SHORT_TEXT)}</Plain>
    </p>
  );
}

const Facts = ({ children }: { children: ReactNode }) => (
  <dl className="search-facts">{children}</dl>
);

const Fact = ({ name, children }: { name: string; children: ReactNode }) => (
  <div>
    <dt>{name}</dt>
    <dd>{children}</dd>
  </div>
);

function Agents({ ids, known }: { ids: readonly string[]; known: Known }) {
  if (ids.length === 0) return "None";
  const places = [...known.agents.keys()];
  return (
    <span className="search-agents">
      {ids.map((id) => {
        const name = known.agents.get(id)?.name;
        return (
          <span key={id}>
            <Avatar name={written(name)} place={places.indexOf(id)} />
            <Name of={name} />
          </span>
        );
      })}
    </span>
  );
}

function Inside({
  title,
  none,
  more,
  children,
}: {
  title: string;
  none: string;
  more: boolean;
  children: readonly ReactNode[];
}) {
  if (children.length === 0) return <p className="note">{none}</p>;
  return (
    <section className="search-inside" aria-label={title}>
      <h3>{title}</h3>
      <ul>{children}</ul>
      {more && <p className="note">And more.</p>}
    </section>
  );
}

/** Not in the middle of a character. */
const cut = (text: string, most: number): string =>
  text.length <= most
    ? text
    : `${[...text.slice(0, most)].slice(0, -1).join("")}\u2026`;

/** What somebody said, as it looks in the conversation. */
function Said({
  message,
  known,
  now,
  short = false,
  words = [],
}: {
  message: Message;
  known: Known;
  now: number;
  short?: boolean;
  words?: readonly string[];
}) {
  const text = written(message.body);
  const most = short ? SHORT_TEXT : MOST_TEXT;
  return (
    <section className="search-said">
      <p className="search-by">
        <span aria-hidden="true">
          <By of={message} known={known} />
        </span>
        <span>{authorOf(message, known)}</span>
        <span className="soft">{ago(message.created_at, now)}</span>
      </p>
      {message.body === "purged" ? (
        <i>What was said here was deleted for good.</i>
      ) : (
        <Written text={cut(text, most)} words={words} />
      )}
      {!short && text.length > most && (
        <p className="note">The rest is in the session.</p>
      )}
    </section>
  );
}

/** What somebody wrote, with the words in it that are looked for. */
function Written({ text, words }: { text: string; words: readonly string[] }) {
  const body = useRef<HTMLDivElement>(null);
  const blocks = useMemo(
    () => new Markdown().append(text).end().blocks,
    [text],
  );
  useFoundIn(body, blocks, words);
  return (
    <div ref={body}>
      {text.trim() === "" ? (
        <p className="note">Nothing yet.</p>
      ) : (
        <Text blocks={blocks} />
      )}
    </div>
  );
}

const FOUND = "search-found";

/**
 * Marks the words where they are and shows the first of them. The marks are
 * beside the elements and not in them, so the text stays as the chat draws it.
 */
function useFoundIn(
  place: React.RefObject<HTMLElement | null>,
  blocks: unknown,
  words: readonly string[],
): void {
  const typed = words.join(" ");
  // biome-ignore lint/correctness/useExhaustiveDependencies: another text is another place.
  useLayoutEffect(() => {
    const { current } = place;
    if (current === null || typed === "") return;
    const ranges: Range[] = [];
    const walker = document.createTreeWalker(current, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode as globalThis.Text;
      const { marks } = new Searchable(node.data).marked(typed.split(" "));
      for (const { start, end } of marks) {
        const range = new Range();
        range.setStart(node, start);
        range.setEnd(node, end);
        ranges.push(range);
      }
    }
    CSS.highlights.set(FOUND, new Highlight(...ranges));
    const scroller = current.closest(".search-read");
    const first = ranges[0]?.getBoundingClientRect();
    if (scroller && first) {
      const { top, height } = scroller.getBoundingClientRect();
      if (first.bottom > top + height)
        scroller.scrollTop += first.top - top - height / 3;
    }
    return () => void CSS.highlights.delete(FOUND);
  }, [place, blocks, typed]);
}
