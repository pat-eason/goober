// The message box that begins a session: the greeting names it, and below it are
// the project and the agents. Nothing is made and nothing is sent before the
// user presses Start, or Return in the box. What is missing before that can
// work is said above the box, with the way to it, and the text stays. Whoever is new
// here is asked for it after they have said what they want: see setup/first.tsx.

import type { ChatChannel, Project, SkillRef } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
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
import { UsingPlans } from "../chat/plans.tsx";
import { Avatar, ProjectMark } from "../identifiers/marks.tsx";
import { Name, plainName, written } from "../identifiers/names.tsx";
import { isWanted } from "../inbox/view.ts";
import { explainCode } from "../nav/data/problems.ts";
import { type AgentEntry, useAll, useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { GoesToPlan } from "../providers/goes-to-plan.tsx";
import { modelName } from "../providers/model-names.ts";
import { useKnownModels } from "../providers/offer.ts";
import { InsteadNotice, KeyOrPlan } from "../providers/plan-instead.tsx";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  PlusIcon,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { providerName } from "../settings/providers.ts";
import { FIRST, FirstBelow, isLeft } from "../setup/first.tsx";
import { goOn } from "../setup/go-on.tsx";
import { makePlanner, usePlanner } from "../setup/planner.ts";
import type { Open } from "../setup/words.ts";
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
  setup: setupNow,
  isFirst: isNew = false,
  isBelow = false,
  isAside = false,
  below,
}: {
  /** The project in the address. */
  wanted: string | undefined;
  greeting: ReactNode;
  /** What is there before the first answer. */
  setup?: Open | undefined;
  /** Goober is new to the user. The box asks for their work, and for no more. */
  isFirst?: boolean;
  /** Something else comes first, and this is as small as it can be. */
  isBelow?: boolean;
  /** The user has come for that, and has the keyboard there. */
  isAside?: boolean;
  /** What stands below the box for everybody to whom Goober isn't new. */
  below?: ReactNode;
}) {
  const heading = useId();
  const Heading = isBelow ? "h2" : "h1";
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = useAll("agents");
  const { offered, project, choose, ...who } = useNewSession(wanted);
  const { all, usual, chosen, places } = who;
  const planner = usePlanner();
  const start = useAction("Not started.");
  /**
   * What the user has pressed Start on. The agent and the session are there a moment
   * before they are, and until then nothing changes under their eyes.
   */
  const [sent, setSent] = useState<{
    setup: Open | undefined;
    isFirst: boolean;
    first: Participant | undefined;
  }>();
  const { setup, isFirst } = sent ?? { setup: setupNow, isFirst: isNew };
  /** The agent that is only offered so far. */
  const first = sent
    ? sent.first
    : typeof planner === "object" && project !== undefined
      ? planner
      : undefined;
  const participants = first ? [first] : who.participants;
  const lead = first ?? who.lead;
  /** One thing after the other is asked for, and none of them here. */
  const asksFirst = isFirst && setup !== undefined && isLeft(setup);

  const text = useDraft(NEW);
  const [limits, today] = [useLimits(), useToday()];
  const troubles = useTroubles(first ? [first.agent] : all);
  const open = [...channels.values()].filter(({ archived }) => !archived);
  const missing = needOf({
    channels: { all: channels.size, open: open.map(({ id }) => id) },
    projects: { all: projects.size, open: offered.length },
    agents: { all: agents.size, open: all.length },
    offers:
      typeof planner === "string" && planner !== "asking" ? planner : true,
    limits,
    today,
    asked: stillToAnswer(text, participants, lead).map(({ agent }) => agent),
    troubles,
    from: here(),
  });
  const need = asksFirst ? undefined : missing;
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
    if (asksFirst) {
      goOn(setup);
      return false;
    }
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
    void start.run(async () => {
      setSent({ setup, isFirst, first });
      try {
        if (first === undefined)
          return await begin(project.id, participants, lead, text, skill);
        // Whatever becomes of the session, the agent is there after this, and the
        // next click finds it.
        const made = await makePlanner(first, project.channel_id);
        return await begin(project.id, [made], made, text, skill);
      } catch (error) {
        setSent(undefined);
        throw error;
      }
    });
    // The text stays until the session is there.
    return false;
  };

  /** The button was pressed, and there was nothing to do it with. */
  const [isAsked, setIsAsked] = useState(false);
  const isEmpty = text.trim() === "";
  if (isAsked && !isEmpty) setIsAsked(false);
  const ask = () => {
    if (isFirst && isEmpty) setIsAsked(true);
  };
  const isReady = isFirst && !asksFirst && need === undefined;
  const ready =
    isReady && lead
      ? FIRST[first ? "offered" : "ready"](plainName(lead.agent.name))
      : undefined;
  useEffect(() => {
    // For whoever comes back from the last step, and not for whoever opens the app.
    if (ready !== undefined && location.hash !== "") announce(ready);
  }, [ready]);

  const box = (
    <section
      className="home-card"
      data-below={isBelow || undefined}
      ref={card}
      aria-labelledby={heading}
      onSubmit={ask}
      onKeyDown={({ key, target }) => {
        if (key === "Enter" && target instanceof HTMLTextAreaElement) ask();
      }}
    >
      <Composer
        ref={field}
        line={NEW}
        label={{ id: heading }}
        hint={
          isFirst
            ? FIRST.hint
            : "Describe the idea, or the thing that's bugging you"
        }
        participants={participants}
        project={project}
        lead={lead}
        send={send}
        busy={false}
        action={{
          name: asksFirst ? FIRST.plan : "Start",
          busy: start.busy,
          ready:
            asksFirst || ((!need || limitsMissing) && participants.length > 0),
        }}
        // What else is missing is said above the field.
        nobody={!asksFirst && project && all.length > 0 ? NOBODY : ""}
        after={<UsingPlans participants={participants} />}
        isHeld={asksFirst || (need !== undefined && !limitsMissing)}
        before={
          <>
            <Heading className="home-greeting" id={heading}>
              {isBelow
                ? "Start something new"
                : isFirst
                  ? FIRST.asks
                  : greeting}
            </Heading>
            {isFirst && <p className="first-lead">{ready ?? FIRST.lead}</p>}
            {need && <Missing key={need.code} need={need} />}
            {need === undefined && project && (
              <Folder key={project.id} project={project} />
            )}
          </>
        }
        choices={
          !asksFirst && (
            <>
              {project && (
                <ProjectChoice
                  project={project}
                  offered={offered}
                  channels={channels}
                  choose={(project) => choose({ project })}
                />
              )}
              {project && !first && all.length > 0 && (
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
              {first && <OfferedAgent agent={first.agent} />}
            </>
          )
        }
      />
      {isAsked && (
        <p className="first-ask" role="alert">
          {FIRST.empty}
        </p>
      )}
      {first && !asksFirst && need === undefined && project && (
        <GoesToPlan
          who={{
            names: [plainName(first.agent.name)],
            provider: first.agent.provider,
          }}
          where={{ channel: project.channel_id }}
          wasSaid={false}
        />
      )}
      {start.problem !== undefined && <Problem>{start.problem}</Problem>}
    </section>
  );
  return (
    <>
      {box}
      {isFirst && setup ? <FirstBelow setup={setup} /> : below}
    </>
  );
}

/** Who answers somebody without an agent, and the form that changes that. */
function OfferedAgent({
  agent: { name, provider, model },
}: Pick<Participant, "agent">) {
  const known = useKnownModels();
  const who = plainName(name);
  return (
    <span className="offered-agent">
      <Avatar name={written(name)} place={0} />
      <span className="offered-agent-name">
        <b>{who}</b>{" "}
        <span className="soft">
          {model === ""
            ? providerName(provider)
            : modelName(known, provider, model)}
        </span>
      </span>
      <ButtonLink
        weight="quiet"
        href={placeOf.newAgentFor(here())}
        aria-label={`Change ${who}`}
      >
        Change
      </ButtonLink>
    </span>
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
