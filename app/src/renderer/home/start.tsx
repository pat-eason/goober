// The message box that begins a session: the greeting names it, and below it are
// the project and the agents. Nothing is made and nothing is sent before the
// user presses Start, or Return in the box. What is missing before that can
// work is said above the box, with the way to it, and the text stays.

import type { ChatChannel, Project } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  Composer,
  type ComposerHandle,
  type Participant,
} from "../chat/composer.tsx";
import { stillToAnswer } from "../chat/data/mentions.ts";
import { outbox, useDraft, useToday } from "../chat/data/talk.ts";
import { Avatar, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import {
  type AgentEntry,
  createSession,
  useAll,
  useLimits,
} from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { chooseLimits } from "../settings/limits-first.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  PlusIcon,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { useFolder } from "../workspaces/folder-line.tsx";
import {
  leadOf,
  offeredAgents,
  offeredProjects,
  usualAgents,
  usualProject,
} from "./choices.ts";
import { type Need, needOf } from "./needs.ts";
import { useTroubles } from "./troubles.ts";

/** Where the draft is kept. No session has this id. */
const NEW = { session: "new-session" };

/** So many agents are all shown. Of more, only those who are usual here. */
const FEW = 6;

const NOBODY = "Choose who answers you.";

/** What the user has chosen. The rest follows from what they did last. */
interface Choice {
  project?: string | undefined;
  agents?: readonly string[] | undefined;
}

/** Kept like the draft, for when the user has to go and add a key first. */
let kept: Choice = {};

/** Puts the keyboard into the box, where there is one already. */
export function toMessageBox(): boolean {
  const box = document.querySelector<HTMLElement>(".home-card textarea");
  box?.focus();
  return box !== null;
}

/** Puts words into the box, after what is there. The user sends them. */
export const addToMessageBox = (words: string): void =>
  outbox.addToDraft(NEW, words);

export function Start({
  wanted,
  greeting,
}: {
  /** The project in the address. */
  wanted: string | undefined;
  greeting: ReactNode;
}) {
  const heading = useId();
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  const [choice, setChoice] = useState(() => {
    if (wanted !== undefined && wanted !== kept.project)
      kept = { project: wanted };
    return kept;
  });
  const choose = (change: Choice) => {
    kept = { ...choice, ...change };
    setChoice(kept);
  };

  const offered = offeredProjects(projects, channels, wanted);
  const project =
    offered.find(({ id }) => id === choice.project) ??
    usualProject(offered, sessions);
  const channel = channels.get(project?.channel_id ?? "");
  const all = offeredAgents(agents, channel, project);
  const usual = usualAgents(all, sessions, channel, project);
  const chosen = choice.agents ?? usual;
  const places = useMemo(() => [...agents.keys()], [agents]);
  const participants = all.flatMap((agent): Participant[] => {
    const { id, handle } = agent;
    // Nobody can answer before there is a project to talk about.
    if (project === undefined || !chosen.includes(id)) return [];
    return [{ id, handle: written(handle), agent, place: places.indexOf(id) }];
  });
  const leader = leadOf(
    participants.map(({ id }) => id),
    channel,
  );
  const lead = participants.find(({ id }) => id === leader);

  const text = useDraft(NEW);
  const [limits, today] = [useLimits(), useToday()];
  const troubles = useTroubles(all);
  const open = [...channels.values()].filter(({ archived }) => !archived);
  const need = needOf({
    channels: { all: channels.size, open: open.map(({ id }) => id) },
    projects: { all: projects.size, open: offered.length },
    agents: { all: agents.size, open: all.length },
    limits,
    today,
    asked: stillToAnswer(text, participants, lead).map(({ agent }) => agent),
    troubles,
  });

  const card = useRef<HTMLElement>(null);
  const field = useRef<ComposerHandle>(null);
  useEffect(() => {
    // After the frame around it, which gives the keyboard to the screen.
    queueMicrotask(() => field.current?.focus());
  }, []);

  const start = useAction("Not started.");
  /** Whoever was sent to the agents goes on in the box after that. */
  const comesBack = useRef(false);
  const send = (text: string): boolean => {
    const to = (selector: string) =>
      card.current?.querySelector<HTMLElement>(selector)?.focus();
    if (need || project === undefined) {
      to(".home-need .button");
      return false;
    }
    if (participants.length === 0) {
      comesBack.current = true;
      announce(NOBODY);
      to(".agent-choice");
      return false;
    }
    void start.run(async () => {
      const id = await createSession({
        project_id: project.id,
        agents: participants.map(({ id }) => id),
        ...(lead ? { lead: lead.id } : {}),
      });
      outbox.setDraft(NEW, "");
      kept = {};
      void outbox.send({ session: id }, text);
      announce("Sent.");
      goTo(placeOf.session(id));
    });
    // The text stays until the session is there.
    return false;
  };

  return (
    <section className="home-card" ref={card} aria-labelledby={heading}>
      <Composer
        ref={field}
        line={NEW}
        label={{ id: heading }}
        hint="Describe the idea, or the thing that's bugging you"
        participants={participants}
        lead={lead}
        send={send}
        busy={false}
        action={{
          name: "Start",
          busy: start.busy,
          ready: need === undefined && participants.length > 0,
        }}
        // What else is missing is said above the field.
        nobody={project && all.length > 0 ? NOBODY : ""}
        before={
          <>
            <h1 className="home-greeting" id={heading}>
              {greeting}
            </h1>
            {need && <Missing key={need.code} need={need} />}
            {need === undefined && project && (
              <Folder key={project.id} project={project} />
            )}
          </>
        }
        choices={
          <>
            {project && (
              <ProjectChoice
                project={project}
                offered={offered}
                channels={channels}
                choose={(project) => choose({ project })}
              />
            )}
            {project && all.length > 0 && (
              <AgentChoices
                key={project.id}
                all={all}
                usual={usual}
                chosen={chosen}
                places={places}
                choose={(agents) => {
                  choose({ project: project.id, agents });
                  if (comesBack.current) field.current?.focus();
                  comesBack.current = false;
                }}
              />
            )}
          </>
        }
      />
      {start.problem !== undefined && <Problem>{start.problem}</Problem>}
    </section>
  );
}

/** What has to come first, and the way there. */
function Missing({ need: { title, text, label, href, code } }: { need: Need }) {
  useEffect(() => announce(`${title} ${text}`), [title, text]);
  return (
    <div className="home-need" data-need={code}>
      <div className="home-need-text">
        <p className="home-need-title">{title}</p>
        <p className="soft">{text}</p>
      </div>
      {href === "limits" ? (
        <Button weight="main" onClick={chooseLimits}>
          {label}
        </Button>
      ) : (
        <ButtonLink weight="main" href={href}>
          {label}
        </ButtonLink>
      )}
    </div>
  );
}

/** The folder of the project isn't as it should be. Talking works without it. */
function Folder({ project }: { project: Project }) {
  const { line } = useFolder(project);
  if (line === undefined) return null;
  return (
    <div className="home-need" data-workspace={project.workspace.state}>
      <p className="home-need-text" role="status">
        {line}
      </p>
      <ButtonLink href={placeOf.project(project.id)}>
        See what you can do
      </ButtonLink>
    </div>
  );
}

function ProjectChoice({
  project,
  offered,
  channels,
  choose,
}: {
  project: Project;
  offered: readonly Project[];
  channels: ReadonlyMap<string, ChatChannel>;
  choose: (id: string) => void;
}) {
  const groups = [...Map.groupBy(offered, ({ channel_id }) => channel_id)];
  const options = (projects: readonly Project[]) =>
    projects.map(({ id, name }) => (
      <option key={id} value={id} dir="auto">
        {plainName(name)}
      </option>
    ));
  return (
    <span className="project-choice">
      <ProjectMark color={project.color} icon={project.icon} />
      <select
        aria-label="Project"
        value={project.id}
        onChange={({ target }) => choose(target.value)}
      >
        {groups.length < 2
          ? options(offered)
          : groups.map(([id, projects]) => (
              <optgroup key={id} label={plainName(channels.get(id)?.name)}>
                {options(projects)}
              </optgroup>
            ))}
      </select>
      <MoreIcon />
    </span>
  );
}

function AgentChoices({
  all,
  usual,
  chosen,
  places,
  choose,
}: {
  all: readonly AgentEntry[];
  usual: readonly string[];
  chosen: readonly string[];
  /** All agents, for the colours. */
  places: readonly string[];
  choose: (agents: string[]) => void;
}) {
  // Whoever is chosen has to be seen, and stays when chosen no more.
  const short = () => [...usual, ...chosen];
  const [few, setFew] = useState<readonly string[] | undefined>(short);
  const isOpen = few === undefined;
  const some = all.filter(
    ({ id }) => (few ?? usual).includes(id) || chosen.includes(id),
  );
  const more = all.length <= FEW ? 0 : all.length - some.length;
  const shown = more === 0 || isOpen ? all : some;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset can't be in a row of text.
    <div className="agent-choices" role="group" aria-label="Who takes part">
      {shown.map(({ id, name }) => {
        const on = chosen.includes(id);
        return (
          <button
            key={id}
            type="button"
            className="agent-choice"
            aria-pressed={on}
            onClick={() =>
              choose(
                on ? chosen.filter((each) => each !== id) : [...chosen, id],
              )
            }
          >
            {on ? (
              <Avatar name={written(name)} place={places.indexOf(id)} />
            ) : (
              <span className="agent-off" aria-hidden="true">
                <PlusIcon />
              </span>
            )}
            <Name of={name} />
          </button>
        );
      })}
      {more > 0 && (
        <Button
          weight="quiet"
          aria-expanded={isOpen}
          onClick={() => setFew(isOpen ? short : undefined)}
        >
          {isOpen ? "Show fewer" : `Show ${more} more`}
        </Button>
      )}
    </div>
  );
}

const MoreIcon = () => (
  <Icon>
    <path d="M4.500 6.500 8 10l3.500-3.500" />
  </Icon>
);
