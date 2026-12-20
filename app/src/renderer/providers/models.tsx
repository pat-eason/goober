// Which models of LiteLLM agents may use, and what each of them costs. The names
// come from whoever runs it. The engine lets only letters, digits and a few signs
// through, and here they are text like any other.

import type { LiteLlmModels, ModelPrice } from "@goober/protocol";
import { useId, useState } from "react";
import { Refusal } from "../nav/data/problems.ts";
import { changeLiteLlmModels } from "../nav/data/workspace.ts";
import { formatDollars, parseDollars, showDollars } from "../settings/money.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  Problem,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { Toggle } from "../settings/parts/saved.tsx";
import { LITELLM } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { useAsking } from "./asking.ts";
import { useLimitOn, useModels, usePrices } from "./data.ts";

/** More than these are shown when somebody asks for them. */
const AT_FIRST = 50;

const join = (...lists: (readonly string[])[]): string[] => [
  ...new Set(lists.flat()),
];

const add = (model: string): Promise<void> =>
  changeLiteLlmModels((now) => join(now, [model]));

const remove = (model: string): Promise<void> =>
  changeLiteLlmModels((now) => now.filter((each) => each !== model));

export function Models({
  found,
  ask: answered,
}: {
  /** What LiteLLM said it has, if it was asked. */
  found: LiteLlmModels | undefined;
  ask: (found: LiteLlmModels) => void;
}) {
  const chosen = useModels();
  // In the order in which they came up, and one that is no longer chosen stays.
  // So no row moves away from under a pointer.
  const [before, setBefore] = useState(chosen);
  const all = join(before, chosen, found?.models ?? []);
  const [most, setMost] = useState(AT_FIRST);
  const shown = all.filter((model, at) => at < most || chosen.includes(model));
  const { prices, put } = usePrices(shown);
  const { busy, problem, ask } = useAsking(answered);
  const heading = useId();
  const left = found?.left_out ?? 0;
  return (
    <section className="models" aria-labelledby={heading}>
      <header>
        <h2 id={heading}>Models to use</h2>
        <Button weight="quiet" busy={busy} onClick={ask}>
          {busy ? "Asking LiteLLM" : "Ask LiteLLM for its list"}
        </Button>
      </header>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <div className="rows">
        {shown.length === 0 && (
          <p className="note">
            None yet. Ask LiteLLM for its list, or add one by its name.
          </p>
        )}
        {shown.map((model) => (
          <Model
            key={model}
            model={model}
            price={prices.get(model)}
            priced={put}
            chosen={chosen.includes(model)}
            choose={(on) => {
              setBefore(all);
              return on ? add(model) : remove(model);
            }}
          />
        ))}
      </div>
      {shown.length < all.length && (
        <div className="buttons">
          <Button onClick={() => setMost(all.length)}>
            Show {all.length - shown.length} more
          </Button>
        </div>
      )}
      {left > 0 && (
        <p className="note">
          LiteLLM has {left} more that can't be used here, because of{" "}
          {left === 1 ? "its name" : "their names"} or because there are too
          many.
        </p>
      )}
      <AddModel />
      <p className="note">
        Your spending limits count with these prices and with the tokens that
        LiteLLM reports. Goober can't check what it reports.
      </p>
    </section>
  );
}

function Model({
  model,
  price,
  priced,
  chosen,
  choose,
}: {
  model: string;
  /** Undefined until it is known. */
  price: ModelPrice | undefined;
  priced: (price: ModelPrice) => void;
  chosen: boolean;
  choose: (on: boolean) => Promise<void>;
}) {
  const limitOn = useLimitOn();
  const [open, setOpen] = useState(false);
  const rates = price?.rates;
  const note =
    price === undefined
      ? "\u00a0"
      : !rates
        ? limitOn
          ? "No price, so it can't be used while a spending limit is on"
          : "No price, so Goober can't count what it costs"
        : chosen
          ? "Ready to use"
          : "Not in use";
  return (
    <Toggle
      name={<span className="code">{model}</span>}
      note={note}
      on={chosen}
      save={async (on) => {
        await choose(on);
        if (on && price && !rates) setOpen(true);
      }}
      end={
        <>
          <div className="row-end">
            {rates && (
              <span>
                {showDollars(rates.input)} reading, {showDollars(rates.output)}{" "}
                writing
              </span>
            )}
            {price && (
              <Button
                weight="quiet"
                aria-expanded={open}
                aria-label={`${rates ? "Change price" : "Enter a price"} for ${model}`}
                onClick={() => setOpen(!open)}
              >
                {rates ? "Change price" : "Enter a price"}
              </Button>
            )}
          </div>
          {open && price && (
            <PriceFields
              price={price}
              limitOn={limitOn === true}
              close={() => setOpen(false)}
              saved={async (next) => {
                priced(next);
                setOpen(false);
                announce("Price saved.");
                // It was entered so that agents can use it.
                if (!rates && !chosen) await choose(true);
              }}
            />
          )}
        </>
      }
    />
  );
}

/** What somebody pays for a model, for a million tokens. */
function PriceFields({
  price: { model, rates },
  limitOn,
  saved,
  close,
}: {
  price: ModelPrice;
  limitOn: boolean;
  saved: (price: ModelPrice) => Promise<void>;
  close: () => void;
}) {
  const start = (rate: number | undefined) =>
    rate === undefined ? "" : formatDollars(rate);
  const [input, setInput] = useState(start(rates?.input));
  const [output, setOutput] = useState(start(rates?.output));
  const { busy, problem, run } = useAction("Not saved.");
  const save = () =>
    run(async () => {
      const prices = {
        input: parseDollars(input),
        output: parseDollars(output),
      };
      if (prices.input === undefined || prices.output === undefined)
        throw new Refusal("Enter both prices in dollars, such as 2.50.");
      await saved(
        await call("price.set", {
          provider: LITELLM,
          model,
          input: prices.input,
          output: prices.output,
        }),
      );
    });
  return (
    <form
      className="price-fields"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") close();
      }}
    >
      <p>
        {rates
          ? "Enter what you pay for this model now."
          : `Goober can't count what this model costs${limitOn ? ", and you have a spending limit on" : ""}. Enter what you pay for it, and agents can use it.`}
      </p>
      <div className="price-line">
        <TextField
          label="Reading, $ per million tokens"
          inputMode="decimal"
          placeholder="0.00"
          value={input}
          onText={setInput}
        />
        <TextField
          label="Writing, $ per million tokens"
          inputMode="decimal"
          placeholder="0.00"
          value={output}
          onText={setOutput}
        />
        <Button type="submit" weight="main" busy={busy}>
          Save price
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </form>
  );
}

function AddModel() {
  const [name, setName] = useState("");
  const { busy, problem, run, forget } = useAction("Not added.");
  const submit = () =>
    run(async () => {
      const model = name.trim();
      if (model === "") return;
      await add(model);
      setName("");
      announce(`${model} added.`);
    });
  return (
    <form
      className="add-model"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <input
        className="input"
        type="text"
        autoComplete="off"
        spellCheck={false}
        aria-label="Add a model by name"
        aria-invalid={problem !== undefined || undefined}
        placeholder="Add a model by name"
        value={name}
        onChange={({ target }) => {
          setName(target.value);
          forget();
        }}
      />
      {name.trim() !== "" && (
        <Button type="submit" busy={busy}>
          Add
        </Button>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </form>
  );
}
