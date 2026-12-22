// What a model costs. Goober knows many prices and not all of them, and without
// one it can't keep to a limit. So the user enters what the provider's price
// page says.

import type { ModelPrice, ModelRates } from "@goober/protocol";
import { useCallback, useState } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { Refusal } from "../nav/data/problems.ts";
import { call } from "../shell/engine.ts";
import { formatDollars, parseDollars, showDollars } from "./money.ts";
import { announce } from "./parts/messages.ts";
import { Button, Problem, TextField, useAction } from "./parts/parts.tsx";

/** Asks for a price where there is none, and shows one that the user entered. */
export function PriceCard({
  provider,
  model,
}: {
  provider: string;
  model: string;
}) {
  const ask = useCallback(
    () => call("price.get", { provider, model }),
    [provider, model],
  );
  const { answer, again } = useAnswer(ask);
  const [changing, setChanging] = useState(false);
  if (answer.state === "asking") return null;
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  const { rates, entered } = answer.value;
  if (rates !== null && !changing)
    return (
      <Known rates={rates} entered={entered} change={() => setChanging(true)} />
    );
  return (
    <PriceForm
      provider={provider}
      model={model}
      rates={rates}
      done={() => {
        setChanging(false);
        again();
      }}
    />
  );
}

function Known({
  rates,
  entered,
  change,
}: {
  rates: ModelRates;
  entered: boolean;
  change: () => void;
}) {
  return (
    <div className="card" data-price={entered ? "entered" : "known"}>
      <span>
        {entered ? "You entered " : "It costs "}
        {showDollars(rates.input)} reading and {showDollars(rates.output)}{" "}
        writing, for a million tokens
      </span>
      <Button weight="quiet" onClick={change}>
        Change price
      </Button>
    </div>
  );
}

/** `rates` is what there is already, if the user wants to correct it. */
export function PriceForm({
  provider,
  model,
  rates,
  done,
}: {
  provider: string;
  model: string;
  rates: ModelRates | null;
  done: (price: ModelPrice) => void;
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
      const price = await call("price.set", {
        provider,
        model,
        input: prices.input,
        output: prices.output,
      });
      announce("Price saved.");
      done(price);
    });

  return (
    <form
      className="card price"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <p className="wide">
        {rates === null && "Goober doesn't know what this model costs. "}
        Enter the price for a million tokens from the provider's price page.
        While a limit is on, a model without a price can't be used.
      </p>
      <div className="two wide">
        <TextField
          label="What goes in, dollars"
          inputMode="decimal"
          value={input}
          onText={setInput}
        />
        <TextField
          label="What comes out, dollars"
          inputMode="decimal"
          value={output}
          onText={setOutput}
        />
      </div>
      <p className="note wide">
        Text that the provider keeps for a while counts at the highest price it
        has for that.
      </p>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <div className="buttons">
        <Button type="submit" busy={busy}>
          Save price
        </Button>
      </div>
    </form>
  );
}
