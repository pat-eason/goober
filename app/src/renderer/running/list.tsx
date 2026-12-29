// The list of everything that runs, beside the terminals of the home folder. It
// only looks: a click leads to the tab, and stopping is done there.

import type { WaitingMark } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useState } from "react";
import { ProjectMark } from "../identifiers/marks.tsx";
import {
  isNamesake,
  marked,
  Name,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { useOne } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { Ready } from "../nav/ready.tsx";
import { wayToProgram } from "../session/address.ts";
import { toast } from "../settings/parts/messages.ts";
import { useMarks } from "../workarea/data/marks.ts";
import { nameOfTool } from "../workarea/kinds/coding-run.tsx";
import { KindIcon } from "../workarea/kinds/icon.tsx";
import { fullName, useFacts } from "../workarea/kinds/kinds.ts";
import { thingOf } from "../workarea/layout/tree.ts";
import { StateMark } from "../workarea/state-mark.tsx";
import {
  type InProject,
  type InSession,
  type Program,
  useEverything,
} from "./data.ts";
import "./running.css";
import {
  namedBy,
  runWords,
  sinceWords,
  startOf,
  sumWords,
  withTool,
} from "./words.ts";

/** "6 min" is another one by then. */
const A_WHILE = 30_000;

function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), A_WHILE);
    return () => clearInterval(timer);
  }, []);
  return now;
}

export function RunningNav() {
  const everything = useEverything();
  const { home, projects, hidden, stopped } = everything;
  const all = [
    ...projects.flatMap(({ sessions }) =>
      sessions.flatMap(({ programs }) => programs),
    ),
    ...hidden,
    ...home,
  ];
  const tools = all.flatMap(({ run }) => run ?? []);
  return (
    <nav className="tree running" aria-label="Everything that runs">
      <p className="running-title">Running</p>
      <Ready>
        {all.length === 0 ? (
          <p className="empty">
            Nothing runs right now. Terminals and coding tools from all your
            projects will be here.
          </p>
        ) : (
          tools.length > 0 && (
            <p className="running-sum soft" role="status">
              {sumWords(tools.map(({ state }) => state))}
            </p>
          )
        )}
        <ul>
          {projects.map((each) => (
            <Project key={each.project.id} {...each} />
          ))}
          {home.length > 0 && (
            <Group name="Home folder">
              {home.map((each) => (
                <Row key={each.id} program={each} mark={undefined} />
              ))}
            </Group>
          )}
          {hidden.length > 0 && (
            <Group name="In archived channels">
              {hidden.map((each) => (
                <Row key={each.id} program={each} mark={undefined} />
              ))}
            </Group>
          )}
          {stopped.length > 0 && (
            <Group name="Stopped, and can go on">
              {stopped.map((each) => (
                <Stopped key={each.id} program={each} />
              ))}
            </Group>
          )}
        </ul>
      </Ready>
    </nav>
  );
}

function Group({ name, children }: { name: string; children: ReactNode }) {
  const id = useId();
  return (
    <li>
      <p className="running-group soft" id={id}>
        {name}
      </p>
      <ul aria-labelledby={id}>{children}</ul>
    </li>
  );
}

function Project({ project, sessions }: InProject) {
  const { id, name, color, icon } = project;
  const [one] = sessions;
  // What runs is below its project then, and the name is there once.
  const isOne = sessions.length === 1 && isNamesake(one?.session, project);
  return (
    <li>
      <a className="tree-item tree-project" href={placeOf.project(id)}>
        <ProjectMark color={color} icon={icon} />
        <Name of={name} />
      </a>
      <ul>
        {sessions.map((each) => (
          <InOne
            key={each.session?.id ?? "none"}
            project={id}
            session={each.session}
            programs={each.programs}
            isNamed={!isOne}
          />
        ))}
      </ul>
    </li>
  );
}

function InOne({
  project,
  session,
  programs,
  isNamed,
}: InSession & {
  project: string;
  /** The session has a row of its own above them. */
  isNamed: boolean;
}) {
  const here = useMarks(
    session === undefined ? { new: project } : { session: session.id },
    project,
  );
  const nowhere = useMarks(null, project);
  const markOf = ({ kind, id }: Program) => {
    const thing = thingOf({ kind, ref: id });
    return here.get(thing) ?? nowhere.get(thing);
  };
  const rows = programs.map((each) => (
    <Row key={each.id} program={each} mark={markOf(each)} />
  ));
  if (session === undefined || !isNamed) return rows;
  return (
    <li>
      <a
        className="tree-item running-session soft"
        href={placeOf.session(session.id)}
      >
        <SessionName of={session} />
      </a>
      <ul>{rows}</ul>
    </li>
  );
}

function Row({
  program: { kind, id, project, run },
  mark,
}: {
  program: Program;
  mark: WaitingMark | undefined;
}) {
  const now = useNow();
  const facts = useFacts()(kind, id);
  const asks = mark !== undefined && "waiting" in mark;
  return (
    <Line
      kind={kind}
      name={fullName(facts)}
      words={run && withTool(runWords(run, mark, now), facts.given?.by)}
      asks={asks}
      mark={
        (mark !== undefined || facts.works) && (
          <StateMark mark={mark} works={facts.works} />
        )
      }
      go={() => wayToProgram(kind, id, project)}
    />
  );
}

/**
 * Not below its project, so that comes first, unless the tool has said what it
 * worked on. Several of one project are told apart by that alone.
 */
function Stopped({
  program: { kind, id, project, run },
}: {
  program: Program;
}) {
  const now = useNow();
  const facts = useFacts()(kind, id);
  const of = useOne("projects", project ?? "");
  const where = of && written(of.name);
  const tool = nameOfTool(run?.tool ?? "");
  const title = fullName(facts);
  const hasTitle = title !== tool;
  const since = run && sinceWords(run.changed_at, now);
  const by = facts.given ? namedBy(tool) : tool;
  const words = hasTitle ? [since, where, by] : [where && tool, since];
  return (
    <Line
      kind={kind}
      name={hasTitle ? title : (where ?? tool)}
      words={startOf(words.filter((word) => word !== undefined).join(", "))}
      go={() => wayToProgram(kind, id, project)}
    />
  );
}

function Line({
  kind,
  name,
  words,
  asks = false,
  mark,
  go,
}: {
  kind: Program["kind"];
  name: string;
  words: string | undefined;
  asks?: boolean;
  mark?: ReactNode;
  /** Resolves to what takes the user there. */
  go: () => Promise<() => void>;
}) {
  const open = async () => {
    try {
      (await go())();
    } catch (error) {
      toast({ text: explain(error) });
    }
  };
  return (
    <li>
      <button
        type="button"
        className="tree-item running-row"
        title={[name, words].filter(Boolean).join("\n")}
        onClick={() => void open()}
      >
        <span className="running-icon">
          <KindIcon kind={kind} />
        </span>
        <span className="running-what">
          <bdi className="name">{marked(name)}</bdi>
          {words !== undefined && (
            <span
              className="running-words soft"
              data-asks={asks ? "" : undefined}
            >
              <span className="unseen">, </span>
              {words}
            </span>
          )}
        </span>
        {mark && <span className="row-state">{mark}</span>}
      </button>
    </li>
  );
}
