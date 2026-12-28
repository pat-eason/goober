// Which model an agent answers with: one that is listed, or any other one by its
// id. offer.ts has what there is, and this draws it.

import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { Answer } from "../nav/data/answer.ts";
import { here, placeOf } from "../nav/places.ts";
import { showDollars } from "../settings/money.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Choice,
  Problem,
  TextField,
} from "../settings/parts/parts.tsx";
import { isPlan, LITELLM, type Provider } from "../settings/providers.ts";
import {
  daysSince,
  type KnownModel,
  meantModel,
  newestDay,
  OLD_AFTER_DAYS,
  type Source,
  showDay,
} from "./model-names.ts";
import {
  type Chosen,
  type Group,
  groupsOf,
  type Offer,
  sourcesOf,
} from "./offer.ts";
import "./providers.css";

/** `who` is the agent, in a sentence. */
export function ModelList({
  offer,
  chosen,
  choose,
  problem,
  who,
  note: said = `${who} answers with it. You can change it later.`,
  back = [],
}: {
  offer: Answer<Offer>;
  chosen: Chosen;
  choose: (chosen: Chosen) => void;
  problem: (field: string) => string | undefined;
  who: string;
  /** Below the heading. */
  note?: string;
  /** Where the way back from Models and keys leads. */
  back?: readonly string[];
}) {
  const name = useId();
  const note = useId();
  const set = useRef<HTMLFieldSetElement>(null);
  const [opened] = useState(() => new Date());
  const there = offer.state === "answered" ? offer.value : undefined;
  const { groups, isEmpty } = there
    ? groupsOf(there, chosen)
    : { groups: [], isEmpty: false };
  const priced = groups
    .flatMap(({ models }) => models)
    .filter(({ rates }) => rates !== null);
  const day = newestDay(priced);
  const age = day === undefined ? 0 : daysSince(day, opened);
  const meant =
    there && chosen.other
      ? meantModel(
          chosen.model,
          there.known,
          // The one that is chosen beside it comes first.
          sourcesOf(there)
            .map(([id]) => id)
            .sort(
              (a, b) => +(b === chosen.provider) - +(a === chosen.provider),
            ),
        )
      : undefined;
  const refused = problem("model");
  const take = useCallback(
    (provider: Source, model: KnownModel) => {
      choose({ provider, model: model.id, other: false });
      announce(`${model.name} is chosen.`);
      // The button goes away, and the row that it leads to comes.
      requestAnimationFrame(() =>
        set.current
          ?.querySelector<HTMLElement>("input[type=radio]:checked")
          ?.focus(),
      );
    },
    [choose],
  );
  return (
    <fieldset className="plain model-list" ref={set} aria-describedby={note}>
      <legend>Model</legend>
      <div className="model-note" id={note}>
        <p className="note">{said}</p>
        {day !== undefined && (
          <p className="note">
            Prices per million tokens, as of {showDay(day, opened)}.
            {age >= OLD_AFTER_DAYS &&
              ` This list is ${age} days old. Another model works too.`}
          </p>
        )}
      </div>
      {offer.state === "asking" && (
        <p className="note">Getting the list of models.</p>
      )}
      {offer.state === "failed" && <Problem>{offer.problem}</Problem>}
      {groups.map((group) => (
        <Models
          key={group.provider}
          group={group}
          radio={name}
          chosen={chosen}
          choose={choose}
          back={back}
          again={there?.again}
          isLooking={there?.isLooking}
          problem={
            !chosen.other && chosen.provider === group.provider
              ? refused
              : undefined
          }
        />
      ))}
      <div className="model-group">
        <label className="model-row">
          <input
            type="radio"
            name={name}
            checked={chosen.other}
            onChange={() =>
              choose({
                provider: there
                  ? sourceOr(there, chosen.provider)
                  : "anthropic",
                model: "",
                other: true,
              })
            }
          />
          <About name="Another model" note="One that isn't listed, by its id" />
        </label>
        {chosen.other && (
          <div className="model-other">
            <div className="two">
              <Choice
                label="Where its model comes from"
                value={chosen.provider}
                options={there ? sourcesOf(there) : []}
                onChoose={(provider) => choose({ ...chosen, provider })}
                problem={problem("provider")}
              />
              <TextField
                label="The model's id"
                note="As its maker writes it, without spaces."
                value={chosen.model}
                onText={(model) => choose({ ...chosen, model })}
                problem={
                  refused !== undefined && meant
                    ? "This is what the model is called. An agent needs its id."
                    : refused
                }
              />
            </div>
            <div role="status">
              {meant && (
                <p className="model-meant">
                  <span>Did you mean {meant.model.name}?</span>
                  <Button onClick={() => take(meant.provider, meant.model)}>
                    Use {meant.model.name}
                  </Button>
                </p>
              )}
            </div>
          </div>
        )}
      </div>
      {there && (
        <p className="note">
          {isEmpty
            ? `${who} can't answer yet. You choose where models come from in `
            : "Models from other places show up here once you add them in "}
          <a href={placeOf.addKey(undefined, back)}>Models and keys</a>.
        </p>
      )}
    </fieldset>
  );
}

/** The same place, unless a model can't be named by its id there. */
function sourceOr(offer: Offer, provider: Provider): Provider {
  const sources = sourcesOf(offer);
  const [first] = sources;
  return sources.some(([id]) => id === provider)
    ? provider
    : (first?.[0] ?? "anthropic");
}

/** To where a place is set right that can't be used now. */
function WayTo({
  provider,
  back,
}: {
  provider: Provider;
  back: readonly string[];
}) {
  if (isPlan(provider))
    return <a href={placeOf.aPlan(provider, back)}>Open Models and keys</a>;
  return provider === LITELLM ? (
    <a href={placeOf.litellmFor(back)}>Open LiteLLM</a>
  ) : (
    <a href={placeOf.addKey(provider, back)}>Add a key</a>
  );
}

/** Those of one place, with who pays for them. */
function Models({
  group: { provider, name, source, pays, models, first, closed, unlisted },
  radio,
  chosen,
  choose,
  back,
  again,
  isLooking,
  problem,
}: {
  group: Group;
  radio: string;
  chosen: Chosen;
  choose: (chosen: Chosen) => void;
  back: readonly string[];
  /** Asks for a list once more that isn't there. */
  again: (() => void) | undefined;
  isLooking: boolean | undefined;
  problem: string | undefined;
}) {
  const [isLong, setLong] = useState(false);
  const rows = isLong ? models : first;
  const set = useRef<HTMLFieldSetElement>(null);
  // The button goes away when the list comes, and the keyboard goes to the list.
  const hasLooked = useRef(false);
  const look = () => {
    hasLooked.current = true;
    again?.();
  };
  const isMissing = unlisted !== undefined;
  useEffect(() => {
    if (isMissing || !hasLooked.current) return;
    hasLooked.current = false;
    if (document.activeElement !== document.body) return;
    const row = (which: string) =>
      set.current?.querySelector<HTMLElement>(`input${which}`);
    (row(":checked") ?? row(""))?.focus();
  }, [isMissing]);
  return (
    <fieldset
      ref={set}
      className="plain model-group"
      data-provider={provider}
      data-closed={closed !== undefined || undefined}
    >
      <legend>
        <span className="model-place">{name}</span>{" "}
        {pays !== undefined && closed === undefined && (
          <span className="note">{pays}</span>
        )}
      </legend>
      {closed !== undefined && (
        <p className="note">
          {closed} <WayTo provider={provider} back={back} />
        </p>
      )}
      {unlisted && (
        <div className="model-unlisted">
          <p className="note" role="status">
            {unlisted.text}
            {unlisted.next === "row" && (
              <>
                {" "}
                <WayTo provider={provider} back={back} />
              </>
            )}
          </p>
          {unlisted.next === "limits" && (
            <ButtonLink href={placeOf.firstLimits(here())}>
              Choose limits
            </ButtonLink>
          )}
          {unlisted.next === "again" && (
            <Button busy={isLooking} onClick={look}>
              Look again
            </Button>
          )}
        </div>
      )}
      {rows.map((model, at) => (
        <label className="model-row" key={model.id}>
          <input
            type="radio"
            name={radio}
            checked={
              !chosen.other &&
              chosen.provider === provider &&
              chosen.model === model.id
            }
            data-invalid={(problem !== undefined && at === 0) || undefined}
            onChange={() => choose({ provider, model: model.id, other: false })}
          />
          <About
            name={
              <>
                <span className="model-name">{model.name}</span>{" "}
                {model.usual && (
                  <span className="model-usual">Usually the right one</span>
                )}
              </>
            }
          />
          {model.rates && (
            <span className="code">
              {showDollars(model.rates.input)} reading,{" "}
              {showDollars(model.rates.output)} writing
            </span>
          )}
        </label>
      ))}
      {(isLong || rows.length < models.length) && (
        <Button
          weight="quiet"
          aria-expanded={isLong}
          onClick={() => setLong(!isLong)}
        >
          {isLong
            ? `Show fewer from ${source}`
            : `Show all ${models.length} from ${source}`}
        </Button>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </fieldset>
  );
}
