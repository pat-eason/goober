import type { SetLimits, SpendLimit } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { Refusal } from "../nav/data/problems.ts";
import { setLimits, useLimits } from "../nav/data/workspace.ts";
import { addressOf } from "../shell/routes.ts";
import { bothChosen, FIRST } from "./limits-first.ts";
import { formatDollars, parseDollars, showDollars } from "./money.ts";
import { announce, focusAfterOpening } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Problem,
  useSaving,
} from "./parts/parts.tsx";
import type { Section } from "./section.ts";

export const ASK = {
  id: "limits.burst_ask",
  label: "Ask me first",
  note: "When one message and its replies would pass this",
} as const;
export const DAY = {
  id: "limits.daily_stop",
  label: "Stop for the day",
  note: "Nothing more is sent until you raise it",
} as const;

function Limits({ rest }: { rest: readonly string[] }) {
  const limits = useLimits();
  const cards = useRef<HTMLDivElement>(null);
  const first = rest[0] === FIRST;
  const known = limits !== undefined;
  useEffect(() => {
    if (!first || !known) return;
    focusAfterOpening(
      cards.current?.querySelector<HTMLElement>("[data-unchosen] input"),
    );
  }, [first, known]);
  if (limits === undefined) return null;
  const chosen = bothChosen(limits);
  const off = limits.burst_ask === "off" && limits.daily_stop === "off";
  return (
    <>
      {first && !chosen && (
        <p className="card">
          Before Goober sends anything to a model, choose both limits. No limit
          is a choice too.
        </p>
      )}
      <div className="stack limits" ref={cards}>
        <LimitCard
          {...ASK}
          limit={limits.burst_ask}
          save={(burst_ask) => setLimits({ burst_ask })}
        />
        <LimitCard
          {...DAY}
          limit={limits.daily_stop}
          save={(daily_stop) => setLimits({ daily_stop })}
        />
      </div>
      <p className="soft" role="status">
        {!chosen
          ? "Until both are chosen, agents can't answer and nothing is spent."
          : off
            ? "Both limits are off, so nothing stops spending."
            : "A change applies from the next message."}
      </p>
      {first && chosen && rest[1] !== undefined && (
        <div className="buttons">
          <ButtonLink weight="main" href={addressOf(rest[1], ...rest.slice(2))}>
            Go back to where you were
          </ButtonLink>
        </div>
      )}
    </>
  );
}

/**
 * An amount, off, or not chosen yet, which looks different from off. The app
 * never fills in an amount: turning a limit on waits until there is one.
 */
function LimitCard({
  id,
  label,
  note,
  limit,
  save,
}: {
  id: string;
  label: string;
  note: string;
  limit: SpendLimit | null;
  save: (limit: NonNullable<SetLimits["burst_ask"]>) => Promise<void>;
}) {
  const stored =
    limit === null || limit === "off" ? "" : formatDollars(limit.micro_usd);
  const [typed, setTyped] = useState<string>();
  const [turningOn, setTurningOn] = useState(false);
  const { problem, run, forget } = useSaving("Not saved.");
  const amount = useRef<HTMLInputElement>(null);
  const on = limit !== "off" || turningOn;

  const store = async (next: SpendLimit) => {
    const sent = typed;
    if (!(await run(() => save(next)))) return;
    // Unless the user has gone on typing.
    setTyped((now) => (now === sent ? undefined : now));
    setTurningOn(false);
    const said = next === "off" ? "off" : showDollars(next.micro_usd);
    announce(`${label}: ${said}.`);
  };
  const commit = () => {
    const text = typed ?? stored;
    if (text === stored && text !== "") return setTyped(undefined);
    const micro_usd = parseDollars(text);
    if (micro_usd !== undefined) return void store({ micro_usd });
    void run(async () => {
      throw new Refusal(
        `Enter an amount such as 2.50, up to a million dollars, or ${limit === null ? "choose no limit" : "turn the limit off"}.`,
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

  return (
    <div
      className="card"
      data-setting-id={id}
      data-unchosen={limit === null || undefined}
    >
      {limit === null ? (
        <About name={label} note={`${note}. Not chosen yet.`} />
      ) : (
        <label className="limit">
          <input
            type="checkbox"
            checked={on}
            onChange={({ target }) => turn(target.checked)}
          />
          <About
            name={label}
            note={
              turningOn
                ? "Enter an amount. Until then it stays off."
                : on
                  ? note
                  : "Off"
            }
          />
        </label>
      )}
      <form
        className="buttons"
        onSubmit={(event) => {
          event.preventDefault();
          commit();
        }}
      >
        <span className="soft" aria-hidden="true">
          $
        </span>
        <input
          ref={amount}
          className="input amount"
          inputMode="decimal"
          autoComplete="off"
          aria-label={`${label}, dollars`}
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
  if (limits === undefined) return null;
  if (!bothChosen(limits)) return "Not chosen";
  const { daily_stop } = limits;
  if (daily_stop === null || daily_stop === "off") return "No daily limit";
  return `${showDollars(daily_stop.micro_usd)} a day`;
}

export const limits: Section = {
  id: "limits",
  label: "Spending limits",
  title: "Spending limits",
  lead: "For chat agents that use your API keys or your LiteLLM.",
  synonyms: ["budget", "stop spending", "how much it costs"],
  controls: [
    {
      id: ASK.id,
      label: ASK.label,
      kind: "amount",
      synonyms: ["spending", "money", "cost", "budget", "dollars", "message"],
    },
    {
      id: DAY.id,
      label: DAY.label,
      kind: "amount",
      synonyms: ["spending", "money", "cost", "budget", "dollars", "daily"],
    },
  ],
  Component: Limits,
  Hint,
};
