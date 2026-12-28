import { useEffect, useRef, useState } from "react";
import {
  areChosen,
  isUntouched,
  type Limits,
  pairOf,
  type Unit,
} from "../nav/data/limits.ts";
import { Refusal } from "../nav/data/problems.ts";
import { setLimits, useLimits } from "../nav/data/workspace.ts";
import { useChosenPlans, useFacts } from "../providers/place-facts.ts";
import { creditsCost, USAGE_CREDITS } from "../providers/place-words.ts";
import { isSettled, type PlaceId } from "../providers/places.ts";
import { addressOf } from "../shell/routes.ts";
import {
  type LimitCard as Card,
  COUNTED,
  COUNTS_AS,
  fieldName,
  type Limit,
} from "./limit-units.ts";
import { FIRST } from "./limits-first.ts";
import { announce, focusAfterOpening } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Section as Part,
  Problem,
  useSaving,
} from "./parts/parts.tsx";
import { PLANS } from "./providers.ts";
import type { Section } from "./section.ts";

function LimitsPage({ rest }: { rest: readonly string[] }) {
  const limits = useLimits();
  return limits && <Pairs limits={limits} rest={rest} />;
}

/** Who pays, for each of the pairs. */
const PLACES_OF: Readonly<Record<Unit, readonly PlaceId[]>> = {
  requests: PLANS,
  dollars: ["keys", "litellm"],
};

function Pairs({ limits, rest }: { limits: Limits; rest: readonly string[] }) {
  const facts = useFacts({ look: false });
  const plans = PLANS.filter((plan) => facts[plan].chosen);
  // What the user has comes first.
  const units: readonly Unit[] =
    plans.length > 0 ? ["requests", "dollars"] : ["dollars", "requests"];
  const first = rest[0] === FIRST;
  /** Those that somebody was sent for: one of the two is there already. */
  const [wanted] = useState(() => {
    const open = units.filter((unit) => !areChosen(limits, [unit]));
    const half = open.filter((unit) => !isUntouched(limits, [unit]));
    return half.length > 0 ? half : open.slice(0, 1);
  });
  const isChosen = areChosen(limits, wanted);
  // Whoever has only a plan has nothing to say about dollars, and the other way
  // round. Somebody may still come for one of the others, by its name.
  const theirs = units.filter(
    (unit) =>
      PLACES_OF[unit].some((place) => facts[place].chosen) ||
      !isUntouched(limits, [unit]) ||
      COUNTED[unit].cards.some(({ id }) => id === rest[0]) ||
      (first && wanted.includes(unit)),
  );
  const shown = theirs.length === 0 && isSettled(facts) ? units : theirs;
  const cards = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!first) return;
    focusAfterOpening(
      cards.current?.querySelector<HTMLElement>(
        "[data-wanted] [data-unchosen] input",
      ),
    );
  }, [first]);
  return (
    <>
      {first && !isChosen && (
        <p className="card">
          Before Goober sends anything to a model, choose both limits. No limit
          is a choice too.
        </p>
      )}
      <div className="stack" ref={cards}>
        {shown.map((unit) => (
          <div key={unit} data-wanted={wanted.includes(unit) || undefined}>
            <Pair unit={unit} limits={limits} />
            {unit === "requests" &&
              plans.map((plan) => (
                <p className="note limits-credits" key={plan}>
                  {USAGE_CREDITS[plan]}
                  {plan === "claude_plan" &&
                    ` ${creditsCost(shown.includes("dollars"))}`}
                </p>
              ))}
          </div>
        ))}
      </div>
      {first && isChosen && rest[1] !== undefined && (
        <div className="buttons">
          <ButtonLink weight="main" href={addressOf(rest[1], ...rest.slice(2))}>
            Go back to where you were
          </ButtonLink>
        </div>
      )}
    </>
  );
}

const NOT_CHOSEN: Readonly<Record<Unit, string>> = {
  requests: "Until both are chosen, agents on a plan can't answer.",
  dollars:
    "Until both are chosen, agents with a key can't answer and nothing is spent.",
};

function Pair({ unit, limits }: { unit: Unit; limits: Limits }) {
  const { heading, cards, nothingStops } = COUNTED[unit];
  const pair = pairOf(limits, unit);
  return (
    <Part
      title={heading}
      note={unit === "requests" ? COUNTS_AS : "Your API keys and your LiteLLM."}
    >
      <div className="stack limits">
        {cards.map((card, at) => (
          <LimitCard
            key={card.id}
            unit={unit}
            card={card}
            limit={pair[at] ?? null}
            save={(limit) => setLimits(changeOf(unit, { [card.name]: limit }))}
          />
        ))}
      </div>
      <p className="soft" role="status">
        {pair.includes(null)
          ? NOT_CHOSEN[unit]
          : pair.every((limit) => limit === "off")
            ? nothingStops
            : "A change applies from the next message."}
      </p>
    </Part>
  );
}

/** A change of one of the pairs, for the engine. */
export const changeOf = (
  unit: Unit,
  change: Partial<Record<Card["name"], Limit>>,
): Parameters<typeof setLimits>[0] =>
  (unit === "dollars" ? change : { plan: change }) as Parameters<
    typeof setLimits
  >[0];

/**
 * An amount, off, or not chosen yet, which looks different from off. The app
 * never fills in an amount: turning a limit on waits until there is one.
 */
function LimitCard({
  unit,
  card,
  limit,
  save,
}: {
  unit: Unit;
  card: Card;
  limit: Limit | null;
  save: (limit: Limit) => Promise<void>;
}) {
  const { id, label, before, after } = card;
  const { parse, format, show, wrong } = COUNTED[unit];
  const stored = format(limit);
  const [typed, setTyped] = useState<string>();
  const [turningOn, setTurningOn] = useState(false);
  const { problem, run, forget } = useSaving("Not saved.");
  const amount = useRef<HTMLInputElement>(null);
  const on = limit !== "off" || turningOn;

  const store = async (next: Limit) => {
    const sent = typed;
    if (!(await run(() => save(next)))) return;
    // Unless the user has gone on typing.
    setTyped((now) => (now === sent ? undefined : now));
    setTurningOn(false);
    const said = [show(next), next !== "off" && after].filter(Boolean);
    announce(`${label}: ${said.join(" ")}.`);
  };
  const commit = () => {
    const text = typed ?? stored;
    if (text === stored && text !== "") return setTyped(undefined);
    const next = parse(text);
    if (next !== undefined) return void store(next);
    void run(async () => {
      throw new Refusal(
        `${wrong}, or ${limit === null ? "choose no limit" : "turn the limit off"}.`,
      );
    });
  };
  const turn = (on: boolean) => {
    setTyped(undefined);
    forget();
    setTurningOn(on);
    if (!on && limit !== "off") void store("off");
    if (on) requestAnimationFrame(() => amount.current?.focus());
  };
  const about = turningOn
    ? "Enter an amount. Until then it stays off."
    : on
      ? undefined
      : "Off";

  return (
    <div
      className="card"
      data-setting-id={id}
      data-unchosen={limit === null || undefined}
    >
      {limit === null ? (
        <div className="limit">
          <About name={label} />
        </div>
      ) : (
        <label className="limit">
          <input
            type="checkbox"
            checked={on}
            onChange={({ target }) => turn(target.checked)}
          />
          <About name={label} {...(about && { note: about })} />
        </label>
      )}
      <form
        className="buttons"
        onSubmit={(event) => {
          event.preventDefault();
          commit();
        }}
      >
        {before && <span aria-hidden="true">{before}</span>}
        <input
          ref={amount}
          className="input amount"
          inputMode={unit === "dollars" ? "decimal" : "numeric"}
          autoComplete="off"
          aria-label={fieldName(card)}
          aria-description={limit === null ? "Not chosen yet" : undefined}
          aria-invalid={problem !== undefined || undefined}
          disabled={!on}
          value={typed ?? stored}
          onChange={({ target }) => {
            setTyped(target.value);
            forget();
          }}
          onBlur={() => {
            // Only looking at it, or going to the button beside it.
            if (limit !== null && typed !== undefined) commit();
          }}
        />
        <span aria-hidden="true">{after}</span>
        {limit === null && (
          <>
            <Button type="submit">Set</Button>
            <Button weight="quiet" onClick={() => void store("off")}>
              No limit
            </Button>
          </>
        )}
      </form>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

/** How much a day, in the list of sections. */
function Hint() {
  const limits = useLimits();
  const plans = useChosenPlans();
  if (limits === undefined) return null;
  const units: Unit[] = plans.length > 0 ? ["requests"] : [];
  if (plans.length === 0 || areChosen(limits, ["dollars"]))
    units.push("dollars");
  if (!areChosen(limits, units)) return "Not chosen";
  const said = units.flatMap((unit) => {
    const [, stops] = pairOf(limits, unit);
    if (stops === null || stops === "off") return [];
    const amount = COUNTED[unit].show(stops);
    return [unit === "requests" ? `${amount} requests` : amount];
  });
  return said.length === 0 ? "No daily limit" : `${said.join(", ")} a day`;
}

const OTHER_WORDS = {
  requests: ["plan", "subscription", "replies", "usage"],
  dollars: ["spending", "money", "cost", "budget", "dollars", "daily"],
} as const;

export const limits: Section = {
  id: "limits",
  label: "Limits",
  title: "Limits",
  lead: "For chat agents: when Goober asks you first, and when it stops for the day.",
  synonyms: ["spending limits", "budget", "stop spending", "how much it costs"],
  controls: (["dollars", "requests"] as const).flatMap((unit) =>
    COUNTED[unit].cards.map(({ id, label, before, after }) => ({
      id,
      label: `${label} so many ${before ? "dollars " : ""}${after}`,
      kind: "amount" as const,
      synonyms: OTHER_WORDS[unit],
    })),
  ),
  Component: LimitsPage,
  Hint,
};
