// What an agent answers with, and another model for it. Nothing changes while the
// user looks through the list: the button below it says what it will do.

import { useEffect, useRef, useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { type AgentEntry, updateAgent } from "../nav/data/workspace.ts";
import { AGENTS, goTo, placeOf } from "../nav/places.ts";
import { nameWithPlace, usePlace } from "../providers/data.ts";
import { ModelList } from "../providers/model-list.tsx";
import { modelName } from "../providers/model-names.ts";
import { type Chosen, useOffer, wrongModel } from "../providers/offer.ts";
import { announce, focusAfterOpening } from "./parts/messages.ts";
import { About, Button, Problem, useAction } from "./parts/parts.tsx";
import { LITELLM, type Provider } from "./providers.ts";

export function AgentModel({
  agent,
  changing,
  from,
}: {
  agent: AgentEntry;
  /** As in the address, so that a link can open the list. */
  changing: boolean;
  /** For the way back, which stays in the address. */
  from: readonly string[];
}) {
  const { id, provider, model } = agent;
  const offer = useOffer();
  const place = usePlace();
  const known = offer.state === "answered" ? offer.value.known : undefined;
  const name = modelName(known, provider, model);
  const source = nameWithPlace(provider, place);
  const button = useRef<HTMLButtonElement>(null);
  const was = useRef(changing);
  useEffect(() => {
    // The list had the focus, and it is gone.
    if (was.current && !changing) button.current?.focus();
    was.current = changing;
  }, [changing]);
  if (changing) return <Change agent={agent} offer={offer} from={from} />;
  return (
    <div className="card" data-model={model}>
      <About
        name={name}
        note={
          name === model ? (
            `The model, from ${source}`
          ) : (
            <>
              The model, from {source}: <span className="code">{model}</span>
            </>
          )
        }
      />
      <Button ref={button} onClick={() => goTo(placeOf.agentModel(id, from))}>
        Change model
      </Button>
    </div>
  );
}

function Change({
  agent: { id, name, provider, model },
  offer,
  from,
}: {
  agent: AgentEntry;
  offer: ReturnType<typeof useOffer>;
  from: readonly string[];
}) {
  const known = offer.state === "answered" ? offer.value.known : undefined;
  const [picked, setPicked] = useState<Chosen>();
  const [tried, setTried] = useState(false);
  const save = useAction("Not saved.");
  const form = useRef<HTMLFormElement>(null);
  // Those of a proxy have no other name, and are only picked from its list.
  const isListed =
    provider === LITELLM || modelName(known, provider, model) !== model;
  const chosen = picked ?? {
    provider: provider as Provider,
    model,
    other: !isListed,
  };
  const ready = offer.state !== "asking";
  useEffect(() => {
    if (ready)
      focusAfterOpening(
        form.current?.querySelector<HTMLElement>("input[type=radio]:checked"),
      );
  }, [ready]);
  const wrong = wrongModel(chosen);
  const next = modelName(known, chosen.provider, chosen.model.trim());
  const who = plainName(name);
  const close = () => goTo(placeOf.agent(id, from));
  return (
    <form
      ref={form}
      className="stack"
      aria-label={`Another model for ${who}`}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        setTried(true);
        if (wrong !== undefined) {
          requestAnimationFrame(() =>
            form.current?.querySelector<HTMLElement>("[aria-invalid]")?.focus(),
          );
          return;
        }
        void save
          .run(() =>
            updateAgent({
              id,
              provider: chosen.provider,
              model: chosen.model.trim(),
            }),
          )
          .then((done) => {
            if (!done) return;
            announce(`${who} answers with ${next} now.`);
            close();
          });
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") close();
      }}
    >
      <ModelList
        offer={offer}
        chosen={chosen}
        choose={(next) => {
          save.forget();
          setPicked(next);
        }}
        problem={(field) =>
          field === "model" && tried ? (wrong ?? save.problem) : undefined
        }
        who={who}
        note={`${who} answers with it from the next message on.`}
        back={[AGENTS, id, "model"]}
      />
      {save.problem !== undefined && !chosen.other && (
        <Problem>{save.problem}</Problem>
      )}
      <div className="buttons">
        <Button type="submit" weight="main" busy={save.busy}>
          {wrong === undefined ? `Use ${next}` : "Use this model"}
        </Button>
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
