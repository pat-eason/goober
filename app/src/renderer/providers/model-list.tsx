// Which model an agent answers with: one that Goober knows by name, or any other
// one by its id. The names and prices come with the app. No provider is asked
// for them, because that would use the user's key without a click.

import type { ListedModel } from "@goober/protocol";
import { useCallback, useId, useRef, useState } from "react";
import { type Answer, useAnswer } from "../nav/data/answer.ts";
import { explainCode } from "../nav/data/problems.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { showDollars } from "../settings/money.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  About,
  Button,
  Choice,
  Problem,
  TextField,
} from "../settings/parts/parts.tsx";
import {
  COMPANIES,
  type Company,
  companyOptions,
  LITELLM,
  type Provider,
} from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { PickModel } from "./agent.tsx";
import { useModels, useProviderOptions } from "./data.ts";
import {
  daysSince,
  firstModels,
  type KnownModels,
  meantModel,
  newestDay,
  OLD_AFTER_DAYS,
  showDay,
} from "./model-names.ts";
import "./providers.css";

/** What an agent answers with. */
export interface Chosen {
  provider: Provider;
  model: string;
  /** It is entered by its id, and not picked by its name. */
  other: boolean;
}

/** What Goober knows, and which companies there is a key for. */
export interface Offer {
  known: KnownModels;
  keys: ReadonlySet<Company>;
}

const ofEach = async <T,>(
  ask: (provider: Company) => Promise<T>,
): Promise<[Company, T][]> =>
  Promise.all(
    companyOptions.map(
      async ([provider]): Promise<[Company, T]> => [
        provider,
        await ask(provider),
      ],
    ),
  );

const readKnown = async (): Promise<KnownModels> => {
  const lists = await ofEach(
    async (provider) => (await call("models.list", { provider })).models,
  );
  return Object.fromEntries(lists) as Record<Company, ListedModel[]>;
};

/** Undefined until it is known. Everything can be shown without it. */
export function useKnownModels(): KnownModels | undefined {
  const { answer } = useAnswer(readKnown);
  return answer.state === "answered" ? answer.value : undefined;
}

/** Whether there is a key is asked without reading it. */
async function readOffer(): Promise<Offer> {
  const [known, keys] = await Promise.all([
    readKnown(),
    ofEach(async (provider) => {
      try {
        return (await call("secrets.exists", { provider })).exists;
      } catch {
        // The Keychain is locked. The list is of use all the same.
        return false;
      }
    }),
  ]);
  return {
    known,
    keys: new Set(keys.flatMap(([provider, has]) => (has ? [provider] : []))),
  };
}

export const useOffer = (): Answer<Offer> => useAnswer(readOffer).answer;

/** What is chosen before the user has chosen anything. */
export function useUsual(offer: Answer<Offer>): Chosen | undefined {
  const proxy = useSetting("litellm.address");
  const [first = "", ...more] = useModels();
  if (offer.state === "asking") return undefined;
  const other = { provider: "anthropic", model: "", other: true } as const;
  if (offer.state === "failed") return other;
  const { known, keys } = offer.value;
  if (keys.size === 0 && proxy && first !== "")
    return {
      provider: LITELLM,
      model: more.length === 0 ? first : "",
      other: true,
    };
  const company = companyOptions.find(([id]) => keys.has(id))?.[0];
  const provider = company ?? "anthropic";
  const usual = known[provider].find((model) => model.usual);
  return usual ? { provider, model: usual.id, other: false } : other;
}

/** What the app can say about it by itself. The engine has the last word. */
export function wrongModel(chosen: Chosen | undefined): string | undefined {
  if (chosen === undefined)
    return "Goober is still getting the list of models.";
  const id = chosen.model.trim();
  if (id !== "" && !/\s/.test(id)) return undefined;
  return chosen.provider === LITELLM
    ? "Pick one of the models."
    : explainCode("model_invalid");
}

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
  const options = useProviderOptions();
  const set = useRef<HTMLFieldSetElement>(null);
  const [opened] = useState(() => new Date());
  const [all, setAll] = useState<readonly Company[]>([]);
  const known = offer.state === "answered" ? offer.value.known : undefined;
  const keys = offer.state === "answered" ? offer.value.keys : undefined;
  const proxy = useSetting("litellm.address");

  const none = keys?.size === 0;
  const groups = companyOptions.filter(
    ([id]) =>
      keys?.has(id) || none || (!chosen.other && chosen.provider === id),
  );
  const rowsOf = (company: Company): readonly ListedModel[] => {
    const models = known?.[company] ?? [];
    if (all.includes(company)) return models;
    const first = none
      ? models.filter(({ usual }) => usual)
      : firstModels(models);
    // What is chosen is always there.
    const more = models.filter(
      (model) =>
        !chosen.other &&
        chosen.provider === company &&
        chosen.model === model.id &&
        !first.includes(model),
    );
    return [...first, ...more];
  };
  const day = known && newestDay(groups.flatMap(([id]) => known[id]));
  const age = day === undefined ? 0 : daysSince(day, opened);

  const isLiteLlm = chosen.provider === LITELLM;
  const meant =
    known && chosen.other && !isLiteLlm
      ? meantModel(chosen.model, known)
      : undefined;
  const refused = problem("model");
  const take = useCallback(
    (provider: Company, model: ListedModel) => {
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
      {known &&
        groups.map(([company, label]) => {
          const rows = rowsOf(company);
          const count = known[company].length;
          const isLong = all.includes(company);
          return (
            <fieldset className="plain model-group" key={company}>
              <legend className="note">
                {keys?.has(company) ? `With your ${label} key` : label}
              </legend>
              {rows.map((model) => (
                <label className="model-row" key={model.id}>
                  <input
                    type="radio"
                    name={name}
                    checked={
                      !chosen.other &&
                      chosen.provider === company &&
                      chosen.model === model.id
                    }
                    onChange={() =>
                      choose({
                        provider: company,
                        model: model.id,
                        other: false,
                      })
                    }
                  />
                  <About
                    name={
                      <>
                        <span className="model-name">{model.name}</span>{" "}
                        {model.usual && (
                          <span className="model-usual">
                            Usually the right one
                          </span>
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
              {(isLong || rows.length < count) && (
                <Button
                  weight="quiet"
                  aria-expanded={isLong}
                  onClick={() =>
                    setAll(
                      isLong
                        ? all.filter((each) => each !== company)
                        : [...all, company],
                    )
                  }
                >
                  {isLong
                    ? `Show fewer from ${label}`
                    : `Show all ${count} from ${label}`}
                </Button>
              )}
            </fieldset>
          );
        })}
      <div className="model-group">
        <label className="model-row">
          <input
            type="radio"
            name={name}
            checked={chosen.other}
            onChange={() =>
              choose({
                provider: chosen.provider,
                model: "",
                other: true,
              })
            }
          />
          <About
            name="Another model"
            note="One that isn't listed, by the provider's own id"
          />
        </label>
        {chosen.other && (
          <div className="model-other">
            <div className="two">
              <Choice
                label="Where its model comes from"
                value={chosen.provider}
                options={options}
                onChoose={(provider) =>
                  choose({
                    provider,
                    // An id of one means nothing to the other.
                    model: [provider, chosen.provider].includes(LITELLM)
                      ? ""
                      : chosen.model,
                    other: true,
                  })
                }
                problem={problem("provider")}
              />
              {isLiteLlm ? (
                <PickModel
                  value={chosen.model}
                  onChoose={(model) => choose({ ...chosen, model })}
                  problem={refused}
                />
              ) : (
                <TextField
                  label="The model's id"
                  note="As the provider writes it, without spaces."
                  value={chosen.model}
                  onText={(model) => choose({ ...chosen, model })}
                  problem={
                    refused !== undefined && meant
                      ? "This is what the model is called. An agent needs its id."
                      : refused
                  }
                />
              )}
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
      {keys && keys.size < Object.keys(COMPANIES).length && (
        <p className="note">
          {none && !proxy
            ? `${who} needs a key before the first answer. You add it in `
            : "Models from other providers show up here once you add them in "}
          <a href={placeOf.addKey(undefined, back)}>Models and keys</a>.
        </p>
      )}
    </fieldset>
  );
}
