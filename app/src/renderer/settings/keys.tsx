// Where the models of chat agents come from, and the keys for that. A key goes in
// and never comes back: the engine only says whether there is one, and the app
// asks only while a screen that needs to know is open, because macOS can ask the
// user whether Goober may look.
//
// What is typed stays in its field and goes from there into the call. It is
// never in the state of a component, and the field is replaced by a new, empty
// one before the call is made, whatever comes of it.

import type { Agent } from "@goober/protocol";
import { useCallback, useEffect, useRef, useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { useAnswer } from "../nav/data/answer.ts";
import { keysChanged } from "../nav/data/keys.ts";
import { explain, explainCode, hasCode } from "../nav/data/problems.ts";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { useWayBack } from "../nav/way-back.tsx";
import { LiteLlmRow, litellmPage } from "../providers/litellm.tsx";
import { call } from "../shell/engine.ts";
import { chooseLimits, limitsChosen } from "./limits-first.ts";
import { Confirm } from "./parts/confirm.tsx";
import { announce } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Section as Part,
  Problem,
  useAction,
} from "./parts/parts.tsx";
import { PriceForm } from "./price.tsx";
import { COMPANIES, type Company, companyOptions } from "./providers.ts";
import type { Control, Section } from "./section.ts";

/** Whether there is a key for this provider. */
export function useKey(provider: string) {
  const ask = useCallback(
    async () => (await call("secrets.exists", { provider })).exists,
    [provider],
  );
  return useAnswer(ask);
}

/**
 * Whoever was sent here has the way back in the address, behind the key that
 * they came for. The page has a link there, and once a key is saved it is the
 * one thing left to do.
 */
function Keys({ rest: [wanted, ...from] }: { rest: readonly string[] }) {
  const way = useWayBack(from);
  const [saved, setSaved] = useState(false);
  const back = useRef<HTMLAnchorElement>(null);
  useEffect(() => {
    if (saved) back.current?.focus();
  }, [saved]);
  return (
    <Part title="Where chat agents get their models">
      <div className="rows">
        {companyOptions.map(([provider]) => (
          <KeyRow
            key={provider}
            provider={provider}
            wanted={wanted === `keys.${provider}`}
            {...(way && { saved: () => setSaved(true) })}
          />
        ))}
        <LiteLlmRow from={from} />
      </div>
      {way && saved && (
        <div className="buttons">
          <ButtonLink ref={back} href={way.href} weight="main">
            Back to {way.name}
          </ButtonLink>
        </div>
      )}
      <p className="note">
        Keys live in the Mac Keychain. Goober can use a key, but can't show it
        to you again. A test sends one short message and costs a fraction of a
        cent.
      </p>
    </Part>
  );
}

/** "Margo uses this", with the names of at most three. */
function users(agents: readonly Agent[]): string {
  if (agents.length === 0) return "No agent uses this yet";
  const names = agents.slice(0, 3).map(({ name }) => plainName(name));
  if (agents.length > 3) names.push(`${agents.length - 3} more`);
  const list = new Intl.ListFormat("en").format(names);
  return `${list} ${agents.length === 1 ? "uses" : "use"} this`;
}

/** What a test came to. */
type Tested = "works" | { problem: string } | { priceless: string };

function KeyRow({
  provider,
  wanted,
  saved,
}: {
  provider: Company;
  /** The user came to add this one, so its field is open if there is none. */
  wanted: boolean;
  /** Takes the keyboard from here once a key is stored. */
  saved?: () => void;
}) {
  const name = COMPANIES[provider];
  const { answer, again } = useKey(provider);
  const agents = [...useAll("agents").values()].filter(
    (agent) => agent.provider === provider && !agent.archived,
  );
  const limits = useLimits();
  /** Undefined until the user has pressed something here. */
  const [chosen, setEditing] = useState<boolean>();
  const [removing, setRemoving] = useState(false);
  const [tested, setTested] = useState<Tested>();
  const { busy, run } = useAction();
  const row = useRef<HTMLDivElement>(null);
  const has = answer.state === "answered" && answer.value;
  const editing = chosen ?? (wanted && answer.state === "answered" && !has);

  /** To where the buttons are again, once what had the focus is gone. */
  const toButtons = () =>
    requestAnimationFrame(() =>
      row.current?.querySelector<HTMLElement>(".row-end button")?.focus(),
    );
  /** The answer before a change. Which buttons there are depends on the next. */
  const before = useRef<typeof answer>(undefined);
  useEffect(() => {
    if (before.current === undefined || before.current === answer) return;
    if (editing || removing) return;
    before.current = undefined;
    toButtons();
  });
  const changed = (said: string) => {
    before.current = answer;
    setTested(undefined);
    setEditing(false);
    again();
    keysChanged();
    announce(said);
  };

  // It can only be tested by asking a model something.
  const [first] = agents;
  const test = (model: string) =>
    run(async () => {
      if (!limitsChosen(limits)) return;
      setTested(undefined);
      try {
        const { problem } = await call("provider.test", { provider, model });
        setTested(
          problem === null ? "works" : { problem: explainCode(problem.code) },
        );
      } catch (error) {
        if (hasCode(error, "limits_not_set")) chooseLimits();
        else if (hasCode(error, "price_unknown"))
          setTested({ priceless: model });
        else setTested({ problem: explain(error) });
      }
    });

  return (
    <div className="row" ref={row} data-setting-id={`keys.${provider}`}>
      <About name={name} note={users(agents)} />
      {!editing && (
        <div className="row-end">
          <span role="status" className={tested === "works" ? "works" : "soft"}>
            {busy
              ? "Testing"
              : tested === "works"
                ? "It works"
                : answer.state === "answered"
                  ? has
                    ? "In the Keychain"
                    : "Not added"
                  : ""}
          </span>
          {has && first && (
            <Button
              busy={busy}
              aria-label={`Test ${name}`}
              onClick={() => void test(first.model)}
            >
              Test
            </Button>
          )}
          {answer.state !== "asking" && (
            <Button
              weight={has ? "quiet" : "second"}
              aria-label={`${has ? "Replace" : "Add key"} for ${name}`}
              onClick={() => setEditing(true)}
            >
              {has ? "Replace" : "Add key"}
            </Button>
          )}
          {has && (
            <Button
              weight="quiet"
              aria-label={`Remove key for ${name}`}
              onClick={() => setRemoving(true)}
            >
              Remove
            </Button>
          )}
        </div>
      )}
      {editing && (
        <KeyForm
          provider={provider}
          saved={() => {
            changed(`${name} key saved.`);
            if (saved === undefined) return;
            before.current = undefined;
            saved();
          }}
          cancel={() => {
            setEditing(false);
            toButtons();
          }}
        />
      )}
      {answer.state === "failed" && <Problem>{answer.problem}</Problem>}
      {typeof tested === "object" &&
        ("problem" in tested ? (
          <Problem>{tested.problem}</Problem>
        ) : (
          <PriceForm
            provider={provider}
            model={tested.priceless}
            rates={null}
            done={() => {
              setTested(undefined);
              toButtons();
            }}
          />
        ))}
      {removing && (
        <Confirm
          title={`Remove the ${name} key?`}
          action="Remove key"
          run={async () => {
            await call("secrets.delete", { provider });
            changed(`${name} key removed.`);
          }}
          close={() => setRemoving(false)}
        >
          <p>
            Goober deletes the key from the Mac Keychain.{" "}
            {agents.length > 0 &&
              `${users(agents)}, and can't answer without one. `}
            The agents and what they said stay.
          </p>
          <p className="soft">
            The key goes on working elsewhere. To end that, delete it on the
            provider's website. To use it here again, paste it again.
          </p>
        </Confirm>
      )}
    </div>
  );
}

function KeyForm({
  provider,
  saved,
  cancel,
}: {
  provider: Company;
  saved: () => void;
  cancel: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  /** Another number makes another field, which knows nothing of the last one. */
  const [round, setRound] = useState(0);
  const { busy, problem, run } = useAction("Not saved.");
  // biome-ignore lint/correctness/useExhaustiveDependencies: each field gets the focus once.
  useEffect(() => field.current?.focus(), [round]);

  return (
    <form
      className="key-form"
      onSubmit={async (event) => {
        event.preventDefault();
        if (busy || field.current === null) return;
        const key = field.current.value.trim();
        field.current.value = "";
        setRound(round + 1);
        if (await run(() => call("secrets.set", { provider, key }))) saved();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") cancel();
      }}
    >
      <input
        key={round}
        ref={field}
        className="input"
        type="password"
        autoComplete="off"
        spellCheck={false}
        aria-label={`${COMPANIES[provider]} key`}
        aria-invalid={problem !== undefined || undefined}
        placeholder="Paste the key"
      />
      <Button type="submit" weight="main" busy={busy}>
        Save key
      </Button>
      <Button weight="quiet" onClick={cancel}>
        Cancel
      </Button>
      {problem !== undefined && (
        <Problem>
          {problem} The field is empty again, so paste the key once more.
        </Problem>
      )}
    </form>
  );
}

export const keys: Section = {
  id: "keys",
  label: "Models and keys",
  title: "Models and keys",
  lead: "For chat agents. Coding tools use their own sign-in.",
  synonyms: ["log in", "login", "sign in", "add a key", "add an API key"],
  apart: true,
  controls: [
    ...companyOptions.map(
      ([provider, name]): Control => ({
        id: `keys.${provider}`,
        label: `${name} key`,
        kind: "key",
        synonyms: ["API key", "token", "secret", "provider", "account"],
      }),
    ),
    {
      id: "litellm.address",
      label: "LiteLLM address",
      kind: "text",
      synonyms: ["proxy", "gateway", "base URL", "server", "provider"],
    },
    {
      id: "litellm.auth",
      label: "LiteLLM key",
      kind: "key",
      synonyms: ["API key", "token", "secret", "proxy", "gateway"],
    },
    {
      id: "litellm.models",
      label: "Models from LiteLLM",
      kind: "choice",
      synonyms: ["price", "cost of a model", "proxy", "gateway"],
    },
  ],
  pages: [litellmPage],
  Component: Keys,
};
