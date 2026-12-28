// What a model costs. Goober knows many prices and not all of them, and without
// one it can't keep to a limit. So the user enters what the provider's price
// page says.

import type { ModelPrice, ModelRates } from "@goober/protocol";
import {
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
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
  const button = useRef<HTMLButtonElement>(null);
  const was = useRef(changing);
  useEffect(() => {
    // The form had the focus, and it is gone.
    if (was.current && !changing) button.current?.focus();
    was.current = changing;
  }, [changing]);
  if (answer.state === "asking") return null;
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  const { rates, entered } = answer.value;
  if (rates !== null && !changing)
    return (
      <Known {...{ rates, entered, button }} change={() => setChanging(true)} />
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
      {...(changing && { cancel: () => setChanging(false) })}
    />
  );
}

function Known({
  rates,
  entered,
  button,
  change,
}: {
  rates: ModelRates;
  entered: boolean;
  button: RefObject<HTMLButtonElement | null>;
  change: () => void;
}) {
  return (
    <div className="card" data-price={entered ? "entered" : "known"}>
      <span>
        {entered ? "You entered " : "It costs "}
        {showDollars(rates.input)} reading and {showDollars(rates.output)}{" "}
        writing, for a million tokens
      </span>
      <Button ref={button} weight="quiet" onClick={change}>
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
  cancel,
}: {
  provider: string;
  model: string;
  rates: ModelRates | null;
  done: (price: ModelPrice) => void;
  /** Where there is something to go back to. */
  cancel?: () => void;
}) {
  const start = (rate: number | undefined) =>
    rate === undefined ? "" : formatDollars(rate);
  const [input, setInput] = useState(start(rates?.input));
  const [output, setOutput] = useState(start(rates?.output));
  const { busy, problem, run } = useAction("Not saved.");
  const form = useRef<HTMLFormElement>(null);
  const isAsked = cancel !== undefined;
  useEffect(() => {
    if (isAsked) form.current?.querySelector("input")?.focus();
  }, [isAsked]);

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
      ref={form}
      className="card price"
      onKeyDown={(event) => {
        if (event.key === "Escape") cancel?.();
      }}
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <p className="wide">
        {rates === null
          ? "Goober doesn't know what this model costs. Enter the price for a million tokens from the provider's price page. While a limit is on, a model without a price can't be used."
          : "For a million tokens. The provider's price page has it."}
      </p>
      <div className="two wide">
        <TextField
          label="Reading, dollars"
          inputMode="decimal"
          value={input}
          onText={setInput}
        />
        <TextField
          label="Writing, dollars"
          inputMode="decimal"
          value={output}
          onText={setOutput}
        />
      </div>
      <p className="note wide">
        Cached tokens count at the highest price that the provider has for them.
      </p>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <div className="buttons">
        <Button type="submit" busy={busy}>
          Save price
        </Button>
        {cancel && (
          <Button weight="quiet" onClick={cancel}>
            Cancel
          </Button>
        )}
      </div>
    </form>
  );
}
