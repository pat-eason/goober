// The rows of the list: what it is, where it is, and how it stands. Each says
// that in words, so that no row is told from another by its picture alone.

import type {
  MarkedText,
  RecentSession,
  SearchHit,
  SearchKind,
  StoredText,
  ThreadStatus,
} from "@goober/protocol";
import { type PointerEvent, type ReactNode, useEffect, useRef } from "react";
import { ago, onDay } from "../home/when.ts";
import { Avatar, ChannelMark, ProjectMark } from "../identifiers/marks.tsx";
import {
  isNamesake,
  Name,
  plainName,
  plainSession,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { SettingsIcon } from "../nav/icons.tsx";
import { GoIcon, PlusIcon } from "../settings/parts/parts.tsx";
import { providerName } from "../settings/providers.ts";
import { WaitingDot } from "../shell/icons.tsx";
import { BranchIcon, stateOf } from "../threads/names.tsx";
import { withoutSigns } from "./data/excerpt.ts";
import type { Known } from "./data/known.ts";
import { type Group, KINDS, type Listing, type Row } from "./data/results.ts";
import { ownOf } from "./entries.ts";
import { FileIcon, PlanIcon, SearchIcon, SessionIcon } from "./icons.tsx";
import { Marked } from "./text.tsx";

/** What a row needs to know beside what was found. */
export interface Around {
  known: Known;
  /** What goes on in the sessions that were used last. */
  doing: ReadonlyMap<string, RecentSession>;
  now: number;
  /** Of a switch. */
  isOn: (row: Row) => boolean;
}

/** The pointer has to rest on a row for so long before it is chosen. */
const RESTS = 80;

export function List({
  id,
  listing,
  chosen,
  around,
  choose,
  open,
}: {
  id: string;
  listing: Listing;
  chosen: string | undefined;
  around: Around;
  choose: (key: string) => void;
  open: (row: Row) => void;
}) {
  const list = useRef<HTMLDivElement>(null);
  const rest = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(rest.current), []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: another one is chosen, or it is somewhere else now.
  useEffect(() => {
    list.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [chosen, listing]);
  // On its way to the preview the pointer crosses other rows. And a list that
  // moves below a pointer that rests is no choice either.
  const point = (event: PointerEvent, key: string) => {
    if (event.movementX === 0 && event.movementY === 0) return;
    clearTimeout(rest.current);
    if (key !== chosen) rest.current = setTimeout(() => choose(key), RESTS);
  };
  return (
    <div
      ref={list}
      id={id}
      className="search-list"
      role="listbox"
      aria-label="Results"
      // It can be scrolled, and browsers make that a stop for the Tab key.
      tabIndex={-1}
      onPointerLeave={() => clearTimeout(rest.current)}
    >
      {listing.groups.map((group) => (
        <GroupView key={group.id} id={id} group={group}>
          {group.rows.map((row) => (
            // The keyboard is in the field, which names the one that is chosen.
            // biome-ignore lint/a11y/useKeyWithClickEvents: the field has the keys.
            // biome-ignore lint/a11y/useFocusableInteractive: the same.
            <div
              key={row.key}
              id={optionId(id, row)}
              className="search-row"
              role="option"
              aria-selected={row.key === chosen}
              data-kind={row.kind}
              // Or the field would lose the keyboard.
              onPointerDown={(event) => event.preventDefault()}
              onPointerMove={(event) => point(event, row.key)}
              onClick={() => open(row)}
            >
              <RowView row={row} around={around} />
            </div>
          ))}
        </GroupView>
      ))}
    </div>
  );
}

/** The path of a file is part of its key, and an id has no spaces. */
export const optionId = (list: string, { key }: { key: string }): string =>
  `${list}-${encodeURIComponent(key)}`;

function GroupView({
  id,
  group: { id: name, label },
  children,
}: {
  id: string;
  group: Group;
  children: ReactNode;
}) {
  const heading = `${id}-group-${name}`;
  if (label === undefined)
    return <div className="search-group search-apart">{children}</div>;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset can't be in a list of options.
    <div className="search-group" role="group" aria-labelledby={heading}>
      <div className="search-heading" id={heading}>
        {label}
      </div>
      {children}
    </div>
  );
}

function RowView({ row, around }: { row: Row; around: Around }) {
  switch (row.kind) {
    case "more": {
      const { label = "" } = KINDS.find(({ id }) => id === row.of) ?? {};
      return (
        <Line
          mark={<GoIcon />}
          name={`All ${row.total.toLocaleString("en")} ${label.toLowerCase()}`}
        />
      );
    }
    case "inside":
      return (
        <Line
          mark={<SearchIcon />}
          name={
            <>
              Find "
              <Marked of={{ text: row.text.trim(), marks: [] }} />" in files
            </>
          }
          about={
            <>
              Lines in the files of <Name of={row.in.project.name} />
            </>
          }
        />
      );
    case "start":
      return (
        <Line
          mark={<PlusIcon />}
          name={
            <>
              Start a session about "
              <Marked of={{ text: row.text, marks: [] }} />"
            </>
          }
          about="Puts it in the message box. Nothing is sent yet."
        />
      );
    case "assistant":
      return (
        <Line
          mark={<SearchIcon />}
          name={`Ask ${row.asked.name}`}
          about={`Sends this to ${row.asked.provider}`}
        />
      );
    case "setting":
    case "action":
    case "running": {
      const isOn = around.isOn(row);
      const own = ownOf(row);
      const sign = row.kind === "setting" ? <SettingsIcon /> : <GoIcon />;
      return (
        <Line
          mark={own?.mark ?? sign}
          name={<Marked of={row.name} />}
          about={
            <>
              <Marked of={row.about} />
              {row.known && (
                <>
                  {row.about.text.endsWith(".") ? " Also" : ", also"} known as{" "}
                  <Marked of={row.known} />
                </>
              )}
            </>
          }
          end={
            own?.flip ? (
              <span className="search-switch" data-on={isOn}>
                {isOn ? "On" : "Off"}
                <span className="unseen">
                  , Return turns it {isOn ? "off" : "on"}
                </span>
              </span>
            ) : (
              own?.now
            )
          }
        />
      );
    }
    default:
      return <Thing {...row} around={around} />;
  }
}

/** How something stands, where that is not simply open. */
const STATE: Record<string, string> = {
  closed: "Closed",
  archived: "Archived",
  // Of the folder that a file is in.
  missing: "Folder missing",
};

const DOING: Record<RecentSession["doing"], string | undefined> = {
  quiet: undefined,
  writing: "an agent is writing",
  asking: "waits for your answer",
};

function Thing({
  kind,
  hit,
  name,
  around: { known, doing, now },
}: {
  kind: SearchKind;
  hit: SearchHit;
  name: MarkedText | null;
  around: Around;
}) {
  const state = STATE[hit.state];
  const project = known.projects.get(hit.project_id ?? "");
  const channel = known.channels.get(hit.channel_id ?? "");
  switch (kind) {
    case "session": {
      const last = doing.get(hit.id);
      const goesOn = last && DOING[last.doing];
      return (
        <Line
          mark={last?.doing === "asking" ? <WaitingDot /> : <SessionIcon />}
          name={
            name ? (
              <Marked of={name} />
            ) : (
              <SessionName of={known.sessions.get(hit.id)} />
            )
          }
          about={
            <>
              Session
              {project &&
                !isNamesake(known.sessions.get(hit.id), project) &&
                ` in ${plainName(project.name)}`}
              {goesOn && `, ${goesOn}`}
              {/* Only those that were used last are known to be that. Two can
                  begin with the same words, and the day tells them apart. */}
              {!last &&
                hit.created_at !== null &&
                `, began ${onDay(hit.created_at, now)}`}
            </>
          }
          end={state ?? (last && ago(last.last_at, now))}
        />
      );
    }
    case "message": {
      const { excerpt } = hit;
      const isWritten = hit.author === "agent";
      return (
        <Line
          mark={<By of={hit} known={known} />}
          name={
            excerpt && (
              <Marked of={isWritten ? withoutSigns(excerpt) : excerpt} />
            )
          }
          about={`${authorOf(hit, known)} in ${sessionOf(hit)}`}
          end={hit.created_at !== null && ago(hit.created_at, now)}
        />
      );
    }
    case "thread":
      return (
        <Line
          mark={<BranchIcon />}
          name={name && <Marked of={name} />}
          about={`Thread in ${sessionOf(hit)}`}
          end={
            hit.state !== "open" &&
            stateOf(hit.state as ThreadStatus, undefined)
          }
        />
      );
    case "project": {
      const it = known.projects.get(hit.id);
      return (
        <Line
          mark={it && <ProjectMark color={it.color} icon={it.icon} />}
          name={<Named name={name} of={it?.name} />}
          about={
            <>
              Project{channel && ` in ${plainName(channel.name)}`}
              <Purpose of={hit} />
            </>
          }
          end={state}
        />
      );
    }
    case "channel": {
      const it = known.channels.get(hit.id);
      return (
        <Line
          mark={it && <ChannelMark color={it.color} icon={it.icon} />}
          name={<Named name={name} of={it?.name} />}
          about={
            <>
              Channel
              <Purpose of={hit} />
            </>
          }
          end={state}
        />
      );
    }
    case "agent": {
      const it = known.agents.get(hit.id);
      const by = { author: "agent", agent_id: hit.id };
      return (
        <Line
          mark={<By of={by} known={known} />}
          name={<Named name={name} of={it?.name} />}
          about={
            <>
              Agent @{hit.excerpt && <Marked of={hit.excerpt} />}
              {it && `, ${providerName(it.provider)}`}
            </>
          }
          end={state}
        />
      );
    }
    case "plan_document": {
      const { excerpt } = hit;
      return (
        <Line
          mark={<PlanIcon />}
          name={name && <Marked of={name} />}
          about={
            <>
              Plan by {writerOf(hit, known)}
              {hit.session_id !== null && ` in ${sessionOf(hit)}`}
              {excerpt && (
                <>
                  : <Marked of={withoutSigns(excerpt)} />
                </>
              )}
            </>
          }
          end={state}
        />
      );
    }
    case "file":
      return (
        <Line
          mark={<FileIcon />}
          name={name && <Marked of={name} />}
          about={
            <>
              {/* Its folder, where it is in one. */}
              {hit.excerpt && hit.excerpt.text !== name?.text ? (
                <span className="code">
                  <Marked of={hit.excerpt} />
                </span>
              ) : (
                "File"
              )}
              {project && ` in ${plainName(project.name)}`}
            </>
          }
          end={state}
        />
      );
  }
}

/** One can have lost its name and still be found by something else. */
const Named = ({
  name,
  of,
}: {
  name: MarkedText | null;
  of: StoredText | undefined;
}) => (name ? <Marked of={name} /> : plainName(of));

const Purpose = ({ of: { excerpt } }: { of: SearchHit }) =>
  excerpt && (
    <>
      : <Marked of={excerpt} />
    </>
  );

type ByWhom = Pick<SearchHit, "author" | "agent_id">;

/** Who said it, at the beginning of a sentence. */
export function authorOf(
  { author, agent_id }: ByWhom,
  { agents }: Known,
): string {
  if (author === "agent") return plainName(agents.get(agent_id ?? "")?.name);
  if (author === "assistant") return "The assistant";
  if (author === "outside") return "An outside tool";
  return author === "system" ? "Goober" : "You";
}

/** The same later in a sentence. */
const writerOf = (of: ByWhom, known: Known): string => {
  const name = authorOf(of, known);
  // What somebody is called stays as it is.
  if (of.author === "agent") return name;
  return name.charAt(0).toLowerCase() + name.slice(1);
};

export function By({ of, known }: { of: ByWhom; known: Known }) {
  if (of.author !== "agent") return <SessionIcon />;
  const id = of.agent_id ?? "";
  const name = written(known.agents.get(id)?.name);
  return <Avatar name={name} place={[...known.agents.keys()].indexOf(id)} />;
}

/** The session that a message or a thread is in, as part of a sentence. */
const sessionOf = ({ session_title, session_first_words }: SearchHit): string =>
  plainSession({ title: session_title, first_words: session_first_words });

function Line({
  mark,
  name,
  about,
  end,
}: {
  mark: ReactNode;
  name: ReactNode;
  about?: ReactNode;
  end?: ReactNode;
}) {
  return (
    <>
      <span className="search-mark" aria-hidden="true">
        {mark}
      </span>
      <span className="search-what">
        <span className="search-name">{name}</span>{" "}
        {about !== undefined && <span className="search-about">{about}</span>}
      </span>
      {end && <span className="search-end">{end}</span>}
    </>
  );
}
