// The message box that begins a session: the greeting names it, and below it are
// the project and the agents. Nothing is made and nothing is sent before the
// user presses Start, or Return in the box. What is missing before that can
// work is said above the box, with the way to it, and the text stays.

import type { ChatChannel, Project, SkillRef } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";
import { Composer, type ComposerHandle } from "../chat/composer.tsx";
import { stillToAnswer } from "../chat/data/mentions.ts";
import { outbox, useDraft, useToday } from "../chat/data/talk.ts";
import { UsingPlans } from "../chat/plans.tsx";
import { Avatar, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { isWanted } from "../inbox/view.ts";
import { explainCode } from "../nav/data/problems.ts";
import { type AgentEntry, useAll, useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { InsteadNotice, KeyOrPlan } from "../providers/plan-instead.tsx";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  PlusIcon,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { useEngineStatus } from "../shell/engine.ts";
import { CheckIcon, Icon } from "../shell/icons.tsx";
import { useFolder } from "../workspaces/folder-line.tsx";
import { giveKeys, keepPlace } from "./edge.ts";
import { type Need, needOf } from "./needs.ts";
import { begin, NEW, useNewSession } from "./new-session.ts";
import { useTroubles } from "./troubles.ts";

/** So many agents are all shown. Of more, only those who are usual here. */
const FEW = 6;

const NOBODY = "Choose who answers you.";

/** The end of a problem that is over once the engine is there again. */
const NOT_CONNECTED = explainCode("not_connected");

/** Puts the keyboard into the box, where there is one already. */
export function toMessageBox(): boolean {
  const box = document.querySelector<HTMLTextAreaElement>(
    ":is(.home-card, .new-session) textarea",
  );
  // Another tab can be in front of it.
  if (!box?.checkVisibility()) return false;
  // Whoever writes in it knows where it is.
  if (box.value === "") light(box.closest<HTMLElement>(".home-card"));
  giveKeys(box);
  return true;
}

/** Once for each time that the user asks for it. */
function light(card: HTMLElement | null): void {
  if (card === null) return;
  delete card.dataset["asked"];
  // The browser would take both for no change at all.
  void card.offsetWidth;
  card.dataset["asked"] = "";
}

/** Puts words into the box, after what is there. The user sends them. */
export const addToMessageBox = (words: string): void =>
  outbox.addToDraft(NEW, words);

export function Start({
  wanted,
  greeting,
  isBelow = false,
  isAside = false,
}: {
  /** The project in the address. */
  wanted: string | undefined;
  greeting: ReactNode;
  /** Something else comes first, and this is as small as it can be. */
  isBelow?: boolean;
  /** The user has come for that, and has the keyboard there. */
  isAside?: boolean;
}) {
  const heading = useId();
  const Heading = isBelow ? "h2" : "h1";
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = useAll("agents");
  const { offered, project, choose, ...who } = useNewSession(wanted);
  const { all, usual, chosen, places, participants, lead } = who;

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
    from: here(),
  });
  // Whoever has everything else is one step away from their session.
  const limitsMissing = need?.code === "limits_not_set";

  const card = useRef<HTMLElement>(null);
  const field = useRef<ComposerHandle>(null);
  const begins = useEffectEvent(() => {
    if (isAside || isWanted()) return;
    // After the frame around it, which gives the keyboard to the screen.
    queueMicrotask(() => {
      const box = card.current?.querySelector("textarea");
      if (box) giveKeys(box);
    });
  });
  useEffect(() => begins(), []);
  useEffect(() => {
    if (isBelow && card.current) return keepPlace(card.current);
    return undefined;
  }, [isBelow]);

  const start = useAction("Not started.");
  const { state } = useEngineStatus();
  const connected = useEffectEvent(() => {
    if (start.problem?.endsWith(NOT_CONNECTED)) start.forget();
  });
  useEffect(() => {
    if (state === "connected") connected();
  }, [state]);
  /** Whoever was sent to the agents goes on in the box after that. */
  const comesBack = useRef(false);
  const send = (text: string, skill?: SkillRef): boolean => {
    const to = (selector: string) =>
      card.current?.querySelector<HTMLElement>(selector)?.focus();
    if ((need && !limitsMissing) || project === undefined) {
      to(".home-need .button");
      return false;
    }
    if (participants.length === 0) {
      comesBack.current = true;
      announce(NOBODY);
      to(".agent-choice");
      return false;
    }
    if (limitsMissing) {
      goTo(placeOf.firstLimits(here()));
      return false;
    }
    void start.run(() => begin(project.id, participants, lead, text, skill));
    // The text stays until the session is there.
    return false;
  };

  return (
    <section
      className="home-card"
      data-below={isBelow || undefined}
      ref={card}
      aria-labelledby={heading}
    >
      <Composer
        ref={field}
        line={NEW}
        label={{ id: heading }}
        hint="Describe the idea, or the thing that's bugging you"
        participants={participants}
        project={project}
        lead={lead}
        send={send}
        busy={false}
        action={{
          name: "Start",
          busy: start.busy,
          ready: (!need || limitsMissing) && participants.length > 0,
        }}
        // What else is missing is said above the field.
        nobody={project && all.length > 0 ? NOBODY : ""}
        after={<UsingPlans participants={participants} />}
        isHeld={need !== undefined && !limitsMissing}
        before={
          <>
            <Heading className="home-greeting" id={heading}>
              {isBelow ? "Start something new" : greeting}
            </Heading>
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
export function Missing({
  need: { title, text, label, href, code, keyless },
  weight = "main",
}: {
  need: Need;
  weight?: "main" | "second";
}) {
  useEffect(() => announce(`${title} ${text}`), [title, text]);
  return (
    <div className="home-need" data-need={code}>
      <div className="home-need-text">
        <p className="home-need-title">{title}</p>
        <p className="soft">{text}</p>
        {keyless && <InsteadNotice agent={keyless} />}
      </div>
      <div className="buttons">
        {keyless ? (
          <KeyOrPlan agent={keyless} href={href} label={label} />
        ) : (
          <ButtonLink weight={weight} href={href}>
            {label}
          </ButtonLink>
        )}
      </div>
    </div>
  );
}

/** The folder of the project isn't as it should be. Talking works without it. */
export function Folder({ project }: { project: Project }) {
  const { line } = useFolder(project);
  if (line === undefined) return null;
  return (
    <div className="home-need" data-workspace={project.workspace.state}>
      <p className="home-need-text" role="status">
        {line}
      </p>
      <ButtonLink href={placeOf.projectPage(project.id)}>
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
  /** The one that was pressed last. The others were chosen before. */
  const [last, setLast] = useState<string>();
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
            data-new={(on && id === last) || undefined}
            onClick={() => {
              setLast(id);
              choose(
                on ? chosen.filter((each) => each !== id) : [...chosen, id],
              );
            }}
          >
            {on ? (
              <span className="agent-on">
                <Avatar name={written(name)} place={places.indexOf(id)} />
                <CheckIcon />
              </span>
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
