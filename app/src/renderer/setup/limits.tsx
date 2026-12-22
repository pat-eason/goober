// The two spending limits for somebody who has chosen none yet, with an amount
// in each to begin with. The amounts are the app's suggestions and stay in this
// screen: the engine hears of them at the click of the one button that takes
// them, and until then it has no limit and sends nothing to a model.

import type { SpendLimit, SpendLimits } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { useDraft } from "../chat/data/talk.ts";
import { begin, NEW, useNewSession } from "../home/new-session.ts";
import { useTroubles } from "../home/troubles.ts";
import { plainName } from "../identifiers/names.tsx";
import { setLimits, useLimits, useOne } from "../nav/data/workspace.ts";
import {
  addressFrom,
  goTo,
  NEW as INSIDE,
  PROJECTS,
  placeOf,
} from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { beginIn, draftOfNew, useWho } from "../session/begin.ts";
import { ASK, DAY } from "../settings/limits.tsx";
import { bothChosen } from "../settings/limits-first.ts";
import { formatDollars, parseDollars } from "../settings/money.ts";
import {
  About,
  Button,
  ButtonLink,
  Page,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { LITELLM, providerName } from "../settings/providers.ts";

/** To begin with, in millionths of a dollar. */
const SUGGESTED = { burst_ask: 2_000_000, daily_stop: 10_000_000 } as const;

type Name = keyof typeof SUGGESTED;

/** What is in one of the two cards. */
interface Draft {
  on: boolean;
  typed: string;
}

const NAME = "Spending limits";

/** What was chosen before, or the suggestion. */
const startWith = (limit: SpendLimit | null, suggested: number): Draft => ({
  on: limit !== "off",
  typed: formatDollars(
    limit === null || limit === "off" ? suggested : limit.micro_usd,
  ),
});

function limitOf({ on, typed }: Draft): SpendLimit | undefined {
  if (!on) return "off";
  const micro_usd = parseDollars(typed);
  return micro_usd === undefined ? undefined : { micro_usd };
}

/** `from` is where the user wanted to go on. Empty is Home. */
export function FirstLimits({ from }: { from: readonly string[] }) {
  const limits = useLimits();
  // Whoever has both and comes here by going back is through with this.
  const [over] = useState(() => bothChosen(limits));
  useEffect(() => {
    if (over) location.replace(addressFrom(from));
  }, [over, from]);
  if (limits === undefined || over) return null;
  return <Choose limits={limits} from={from} />;
}

function Choose({
  limits,
  from,
}: {
  limits: SpendLimits;
  from: readonly string[];
}) {
  const way = useWay(from);
  const { title, lead, waiting, starts } = way;
  const [ask, setAsk] = useState(() =>
    startWith(limits.burst_ask, SUGGESTED.burst_ask),
  );
  const [day, setDay] = useState(() =>
    startWith(limits.daily_stop, SUGGESTED.daily_stop),
  );
  const [touched, setTouched] = useState<readonly Name[]>([]);
  const [tried, setTried] = useState(false);
  const form = useRef<HTMLFormElement>(null);
  const store = useAction("Not saved.");
  const on = useAction("Your limits are saved, but the session didn't start.");
  const [burst_ask, daily_stop] = [limitOf(ask), limitOf(day)];
  const none = burst_ask === "off" && daily_stop === "off";
  const suggested = (Object.keys(SUGGESTED) as Name[]).some(
    (name) => limits[name] === null && !touched.includes(name),
  );
  const touch = (name: Name) => setTouched((all) => [...all, name]);

  const submit = () => {
    setTried(true);
    if (burst_ask === undefined || daily_stop === undefined) {
      requestAnimationFrame(() =>
        form.current?.querySelector<HTMLElement>("[aria-invalid]")?.focus(),
      );
      return;
    }
    void store
      .run(() => setLimits({ burst_ask, daily_stop }))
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
        lead={lead}
        before={
          waiting && (
            <div className="waiting-message">
              <p className="note">
                Your message to {waiting.to} waits here. Nothing has been sent.
              </p>
              <p className="said" dir="auto">
                {waiting.text}
              </p>
            </div>
          )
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
          <div className="stack limits">
            <AmountCard
              {...ASK}
              draft={ask}
              change={(draft) => {
                setAsk(draft);
                touch("burst_ask");
              }}
              wrong={tried && burst_ask === undefined}
            />
            <AmountCard
              {...DAY}
              draft={day}
              change={(draft) => {
                setDay(draft);
                touch("daily_stop");
              }}
              wrong={tried && daily_stop === undefined}
            />
          </div>
          <p className="soft" role="status">
            {none
              ? "Both limits are off, so nothing will stop spending."
              : `${suggested ? "Suggested amounts. " : ""}They count once you ${starts === undefined ? "use them" : "start"}.`}
          </p>
          <div className="buttons">
            <Button type="submit" weight="main" busy={store.busy || on.busy}>
              {starts ?? (none ? "Go on without limits" : "Use these limits")}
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
  lead: string;
  /** What the user wrote, and the project that it goes to. */
  waiting?: { to: string; text: string } | undefined;
  /** On the button, when a press of it starts a session as well. */
  starts?: string;
  /** After both are stored. */
  go: () => Promise<void>;
  /** The way on without choosing. */
  no: string;
}

const TWO =
  "Here are two limits to start with. Change them or turn one off, now or later in Settings.";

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
  const agent = useOne(
    "agents",
    session ? (session.lead ?? session.agents[0] ?? "") : leader,
  );
  const text = useDraft(NEW);
  const waits = text.trim() !== "";
  const troubles = useTroubles(next.participants.map(({ agent }) => agent));

  const paid =
    agent === undefined
      ? "Agents answer through a provider that you pay, so every reply costs money."
      : agent.provider === LITELLM
        ? `${plainName(agent.name)} answers through your LiteLLM, and a reply can cost money.`
        : `${plainName(agent.name)} answers with your ${providerName(agent.provider)} key, so every reply costs money.`;
  const lead = `${paid} ${TWO}`;
  const title = "One step before your session starts";

  if (its && !session) {
    const { all, lead: who } = own;
    const name = plainName(its.name);
    const place = { name, href: placeOf.projectPage(its.id) };
    const back = addressFrom(from);
    // Whoever only looked around has nothing to send yet.
    const isWaiting = draft.trim() !== "";
    const canStart = isWaiting && ownTroubles.size === 0 && who !== undefined;
    return {
      title: canStart ? title : NAME,
      lead,
      place,
      waiting: isWaiting ? { to: name, text: draft } : undefined,
      ...(canStart ? { starts: `Start your session in ${name}` } : {}),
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
    return {
      title,
      lead,
      place,
      starts: `Start your session in ${place.name}`,
      go: async () => goTo(placeOf.session(session.id)),
      no: place.href,
    };
  }
  const { project, participants } = next;
  const name = plainName(project?.name);
  const about =
    project !== undefined && (waits || isNew)
      ? {
          place: { name, href: placeOf.projectPage(project.id) },
          waiting: waits ? { to: name, text } : undefined,
        }
      : { place: { name: "Home", href: placeOf.home } };
  // Without a message nobody is asked anything yet, so a key can still be missing.
  const canStart = waits ? troubles.size === 0 : isNew;
  if (canStart && project !== undefined && participants.length > 0)
    return {
      ...about,
      title,
      lead,
      starts: `Start your session in ${name}`,
      go: () => begin(project.id, participants, next.lead, text),
      no: addressFrom(from),
    };
  return {
    ...about,
    title: NAME,
    lead,
    go: async () => goTo(addressFrom(from)),
    no: addressFrom(from),
  };
}

/** On with an amount, or off. Nothing is stored while the user is here. */
function AmountCard({
  id,
  label,
  note,
  draft: { on, typed },
  change,
  wrong,
}: {
  id: string;
  label: string;
  note: string;
  draft: Draft;
  change: (draft: Draft) => void;
  wrong: boolean;
}) {
  const amount = useRef<HTMLInputElement>(null);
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
        <About name={label} note={on ? note : "Off"} />
      </label>
      <div className="buttons">
        <span className="soft" aria-hidden="true">
          $
        </span>
        <input
          ref={amount}
          className="input amount"
          inputMode="decimal"
          autoComplete="off"
          aria-label={`${label}, dollars`}
          aria-invalid={wrong || undefined}
          disabled={!on}
          value={typed}
          onChange={({ target }) => change({ on, typed: target.value })}
        />
      </div>
      {wrong && (
        <Problem>
          Enter an amount such as 2.50, up to a million dollars, or turn the
          limit off.
        </Problem>
      )}
    </div>
  );
}
