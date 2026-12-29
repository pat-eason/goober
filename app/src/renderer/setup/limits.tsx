// The limits for somebody who has chosen none yet, with an amount in each to begin
// with. Only those are here that count for where the agents get their models. The
// amounts are the app's suggestions and stay in this screen: the engine hears of
// them at the click of the one button that takes them, and until then it has no
// limit and sends nothing to a model.

import { useEffect, useRef, useState } from "react";
import { useDraft } from "../chat/data/talk.ts";
import { begin, NEW, useNewSession } from "../home/new-session.ts";
import { useTroubles } from "../home/troubles.ts";
import { plainName } from "../identifiers/names.tsx";
import {
  areChosen,
  type ChangeLimits,
  type Limits,
  pairOf,
  type Unit,
  unitsOf,
} from "../nav/data/limits.ts";
import { setLimits, useAll, useLimits, useOne } from "../nav/data/workspace.ts";
import {
  addressFrom,
  goTo,
  HOME,
  NEW as INSIDE,
  PROJECTS,
  placeOf,
} from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { useFacts } from "../providers/place-facts.ts";
import { USAGE_CREDITS } from "../providers/place-words.ts";
import { inUse, isSettled } from "../providers/places.ts";
import { beginIn, draftOfNew, useWho } from "../session/begin.ts";
import {
  COUNTED,
  COUNTS_AS,
  fieldName,
  type Limit,
  type LimitCard,
} from "../settings/limit-units.ts";
import { changeOf } from "../settings/limits.tsx";
import {
  About,
  Button,
  ButtonLink,
  Page,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import {
  isPlan,
  LITELLM,
  PLANS,
  type PlanId,
  providerName,
} from "../settings/providers.ts";
import { ForWork } from "./for-work.tsx";
import { WhereInSteps } from "./go-on.tsx";

/** What is in one of the cards. */
interface Draft {
  on: boolean;
  typed: string;
  /** The user has been there. Until then it is a suggestion. */
  isTheirs?: boolean;
}

const NAME = "Limits";

/** The ids of the settings of these cards. */
type Drafts = Readonly<Record<string, Draft>>;

/** What was chosen before, or the suggestion. */
function startWith(limits: Limits, units: readonly Unit[]): Drafts {
  const all = units.flatMap((unit) => {
    const { cards, format } = COUNTED[unit];
    const pair = pairOf(limits, unit);
    return cards.map(({ id, suggested }, at): [string, Draft] => {
      const limit = pair[at] ?? null;
      const typed = format(
        limit === null || limit === "off" ? suggested : limit,
      );
      return [id, { on: limit !== "off", typed, isTheirs: limit !== null }];
    });
  });
  return Object.fromEntries(all);
}

/** Undefined when something is typed that is no amount. */
const limitOf = (unit: Unit, { on, typed }: Draft): Limit | undefined =>
  on ? COUNTED[unit].parse(typed) : "off";

/**
 * What the replies are counted in that somebody waits for. Undefined until it is
 * known: whether there is a key takes a moment to find out.
 */
function useUnits(way: Way, from: readonly string[]): Unit[] | undefined {
  const facts = useFacts({ look: false });
  const agent = useOne("agents", from[0] === "agents" ? (from[1] ?? "") : "");
  if (way.asked.length > 0) return unitsOf(way.asked);
  if (agent !== undefined) return unitsOf([agent.provider]);
  // A key can be tried out there, and that costs money.
  if (from[0] === "settings") return ["dollars"];
  if (!isSettled(facts)) return undefined;
  const places = inUse(facts);
  return places.length > 0 ? unitsOf(places) : ["dollars"];
}

/** `from` is where the user wanted to go on. Empty is Home. */
export function FirstLimits({ from }: { from: readonly string[] }) {
  const limits = useLimits();
  const way = useWay(from);
  const units = useUnits(way, from);
  /** Those that were missing when the page opened. They stay after the click. */
  const [asked, setAsked] = useState<readonly Unit[]>();
  if (asked === undefined && limits !== undefined && units !== undefined)
    setAsked(units.filter((unit) => !areChosen(limits, [unit])));
  // Whoever has them all and comes here by going back is through with this.
  const isOver = asked?.length === 0;
  useEffect(() => {
    if (isOver) location.replace(addressFrom(from));
  }, [isOver, from]);
  if (limits === undefined || asked === undefined || isOver) return null;
  return <Choose limits={limits} units={asked} way={way} from={from} />;
}

function Choose({
  limits,
  units,
  way,
  from,
}: {
  limits: Limits;
  units: readonly Unit[];
  way: Way;
  from: readonly string[];
}) {
  const { title, waiting, starts } = way;
  const isStep = from.length === 0 || from[0] === HOME;
  // All of the message where a press of the button sends it, and one line of it
  // where the user goes back to it first.
  const isWhole = !isStep || starts !== undefined;
  const [drafts, setDrafts] = useState(() => startWith(limits, units));
  const [tried, setTried] = useState(false);
  const form = useRef<HTMLFormElement>(null);
  const store = useAction("Not saved.");
  const on = useAction("Your limits are saved, but the session didn't start.");
  const cards = units.flatMap((unit) =>
    COUNTED[unit].cards.map((card) => {
      const draft = drafts[card.id] as Draft;
      return { unit, card, draft, limit: limitOf(unit, draft) };
    }),
  );
  const isOff = (unit: Unit) =>
    cards.every((it) => it.unit !== unit || it.limit === "off");
  const isNothing = units.every(isOff);
  const isSuggested = cards.some(({ draft }) => !draft.isTheirs);

  const submit = () => {
    setTried(true);
    if (cards.some(({ limit }) => limit === undefined)) {
      requestAnimationFrame(() =>
        form.current?.querySelector<HTMLElement>("[aria-invalid]")?.focus(),
      );
      return;
    }
    const change = units.map((unit) =>
      changeOf(
        unit,
        Object.fromEntries(
          cards
            .filter((it) => it.unit === unit)
            .map(({ card, limit }) => [card.name, limit]),
        ),
      ),
    );
    void store
      .run(() => setLimits(Object.assign({}, ...change) as ChangeLimits))
      .then((done) => {
        if (done) void on.run(way.go);
      });
  };
  const problem = store.problem ?? on.problem;
  return (
    <>
      <Trail parts={[way.place, { name: NAME }]} />
      <Page
        title={title}
        lead={leadOf(units, way)}
        before={
          <>
            {isStep && (
              <p className="way-back-line">
                <WhereInSteps />
                {!isWhole && <ForWork />}
              </p>
            )}
            {waiting && isWhole && (
              <div className="waiting-message">
                <p className="note">
                  Your message to {waiting.to} waits here. Nothing has been
                  sent.
                </p>
                <p className="said" dir="auto">
                  {waiting.text}
                </p>
              </div>
            )}
          </>
        }
      >
        <form
          ref={form}
          className="stack"
          aria-label={title}
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            submit();
          }}
        >
          {units.map((unit) => (
            <div key={unit} className="stack limits" data-unit={unit}>
              {units.length > 1 && <h2>{COUNTED[unit].heading}</h2>}
              {cards
                .filter((it) => it.unit === unit)
                .map(({ card, draft, limit }) => (
                  <AmountCard
                    key={card.id}
                    unit={unit}
                    card={card}
                    draft={draft}
                    change={(draft) =>
                      setDrafts((all) => ({
                        ...all,
                        [card.id]: { ...draft, isTheirs: true },
                      }))
                    }
                    wrong={tried && limit === undefined}
                  />
                ))}
              {unit === "requests" &&
                [
                  COUNTS_AS,
                  ...way.plans.map((plan) => USAGE_CREDITS[plan]),
                ].map((text) => (
                  <p className="note" key={text}>
                    {text}
                  </p>
                ))}
            </div>
          ))}
          <p className="soft" role="status">
            {isNothing
              ? units.map((unit) => COUNTED[unit].nothingStops).join(" ")
              : `${isSuggested ? "Suggested limits. " : ""}They count once you ${way.once ?? "use them"}.`}
          </p>
          <div className="buttons">
            <Button type="submit" weight="main" busy={store.busy || on.busy}>
              {starts ??
                (isNothing ? "Go on without limits" : "Use these limits")}
            </Button>
            <ButtonLink weight="quiet" href={way.no}>
              {waiting ? "Not now. Keep the message" : "Not now"}
            </ButtonLink>
          </div>
          {problem !== undefined && <Problem>{problem}</Problem>}
        </form>
      </Page>
    </>
  );
}

interface Way {
  /** What this is about, in the top bar. */
  place: { name: string; href: string };
  title: string;
  /** Who pays, as far as anybody knows whom the user asks. */
  paid: string | undefined;
  /** The providers of those who would answer. */
  asked: readonly string[];
  /** On which they answer, or else those that the user has chosen. */
  plans: readonly PlanId[];
  /** What the user wrote, and the project that it goes to. */
  waiting?: { to: string; text: string } | undefined;
  /** On the button, when a press of it starts a session as well. */
  starts?: string;
  /** What that press does, for "once you". */
  once?: "start" | "go on";
  /** After they are stored. */
  go: () => Promise<void>;
  /** The way on without choosing. */
  no: string;
}

const PAID: Readonly<Record<Unit, string>> = {
  requests: "Replies count toward the limits of your plan.",
  dollars: "You pay for what your agents use, so replies cost money.",
};

function leadOf(units: readonly Unit[], { paid }: Way): string {
  if (units.length > 1)
    return "Replies on a plan count toward its limits, and replies with a key cost money. Here are limits for both to start with. Change them or turn one off, now or later in Settings.";
  const [unit = "dollars"] = units;
  return `${paid ?? PAID[unit]} Here are two limits ${unit === "requests" ? "of Goober's own " : ""}to start with. Change them or turn one off, now or later in Settings.`;
}

/** What comes after this, which is what the button says. */
function useWay(from: readonly string[]): Way {
  const [screen, kind, id = "", part] = from;
  const isSession = screen === PROJECTS && kind === "session";
  const isNew = screen === PROJECTS && kind === "new-session";
  /** One that is still to begin in the workspace of its project. */
  const isInside = screen === PROJECTS && kind === "project" && part === INSIDE;
  const session = useOne("sessions", isSession ? id : "");
  const its = useOne("projects", isInside ? id : (session?.project_id ?? ""));
  const own = useWho(isInside ? its : undefined);
  const draft = useDraft(draftOfNew(isInside ? id : ""));
  const ownTroubles = useTroubles(own.all.map(({ agent }) => agent));
  const next = useNewSession(isNew && id !== "" ? id : undefined);
  const leader = (isInside ? own : next).lead?.id ?? "";
  const agents = useAll("agents");
  const agent = agents.get(
    session ? (session.lead ?? session.agents[0] ?? "") : leader,
  );
  const text = useDraft(NEW);
  const waits = text.trim() !== "";
  const troubles = useTroubles(next.participants.map(({ agent }) => agent));
  const facts = useFacts({ look: false });

  const name = agent && plainName(agent.name);
  const paid =
    agent === undefined
      ? undefined
      : isPlan(agent.provider)
        ? `${name} answers on ${providerName(agent.provider)}, and every reply counts toward its limits.`
        : agent.provider === LITELLM
          ? `${name} answers through your LiteLLM, and a reply can cost money.`
          : `${name} answers with your ${providerName(agent.provider)} key, so every reply costs money.`;
  const title = "One step before your session starts";
  const about = (asked: readonly string[]) => ({
    paid,
    asked,
    plans: PLANS.filter((plan) =>
      asked.length > 0 ? asked.includes(plan) : facts[plan].chosen,
    ),
  });

  if (its && !session) {
    const { all, lead: who } = own;
    const name = plainName(its.name);
    const place = { name, href: placeOf.projectPage(its.id) };
    const back = addressFrom(from);
    // Whoever only looked around has nothing to send yet.
    const isWaiting = draft.trim() !== "";
    const canStart = isWaiting && ownTroubles.size === 0 && who !== undefined;
    return {
      ...about(all.map(({ agent }) => agent.provider)),
      title: canStart ? title : NAME,
      place,
      waiting: isWaiting ? { to: name, text: draft } : undefined,
      ...(canStart
        ? { starts: `Start your session in ${name}`, once: "start" }
        : {}),
      go: async () =>
        goTo(
          canStart
            ? placeOf.session(await beginIn(its.id, { all, lead: who }, draft))
            : back,
        ),
      no: back,
    };
  }
  if (session && its) {
    const place = {
      name: plainName(its.name),
      href: placeOf.projectPage(its.id),
    };
    // Somebody in it may answer with a plan from now on, or with a key.
    const hasBegun = session.first_words !== null || session.title !== null;
    return {
      ...about(session.agents.flatMap((id) => agents.get(id)?.provider ?? [])),
      title: hasBegun ? "One step before your session goes on" : title,
      place,
      starts: hasBegun
        ? "Go on with your session"
        : `Start your session in ${place.name}`,
      once: hasBegun ? "go on" : "start",
      go: async () => goTo(placeOf.session(session.id)),
      no: place.href,
    };
  }
  const { project, participants } = next;
  const to = plainName(project?.name);
  const shared = {
    ...about(participants.map(({ agent }) => agent.provider)),
    ...(project !== undefined && (waits || isNew)
      ? {
          place: { name: to, href: placeOf.projectPage(project.id) },
          waiting: waits ? { to, text } : undefined,
        }
      : { place: { name: "Home", href: placeOf.home } }),
  };
  // Without a message nobody is asked anything yet, so a key can still be missing.
  const canStart = waits ? troubles.size === 0 : isNew;
  if (canStart && project !== undefined && participants.length > 0)
    return {
      ...shared,
      title,
      starts: `Start your session in ${to}`,
      once: "start",
      go: () => begin(project.id, participants, next.lead, text),
      no: addressFrom(from),
    };
  return {
    ...shared,
    title: NAME,
    go: async () => goTo(addressFrom(from)),
    no: addressFrom(from),
  };
}

/** On with an amount, or off. Nothing is stored while the user is here. */
function AmountCard({
  unit,
  card,
  draft: { on, typed },
  change,
  wrong,
}: {
  unit: Unit;
  card: LimitCard;
  draft: Draft;
  change: (draft: Draft) => void;
  wrong: boolean;
}) {
  const amount = useRef<HTMLInputElement>(null);
  const { id, label, before, after } = card;
  return (
    <div className="card" data-setting-id={id}>
      <label className="limit">
        <input
          type="checkbox"
          checked={on}
          onChange={({ target }) => {
            change({ on: target.checked, typed });
            if (target.checked)
              requestAnimationFrame(() => amount.current?.focus());
          }}
        />
        <About name={label} {...(!on && { note: "Off" })} />
      </label>
      <div className="buttons">
        {before && <span aria-hidden="true">{before}</span>}
        <input
          ref={amount}
          className="input amount"
          inputMode={unit === "dollars" ? "decimal" : "numeric"}
          autoComplete="off"
          aria-label={fieldName(card)}
          aria-invalid={wrong || undefined}
          disabled={!on}
          value={typed}
          onChange={({ target }) => change({ on, typed: target.value })}
        />
        <span aria-hidden="true">{after}</span>
      </div>
      {wrong && (
        <Problem>{COUNTED[unit].wrong}, or turn the limit off.</Problem>
      )}
    </div>
  );
}
