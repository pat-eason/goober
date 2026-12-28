// Where the models of chat agents come from, and the keys for that. A key goes in
// and never comes back: the engine only says whether there is one, and the app
// asks only while a screen that needs to know is open, because macOS can ask the
// user whether Goober may look.

import { useCallback, useEffect, useRef, useState } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { keysChanged } from "../nav/data/keys.ts";
import { explain, explainCode, hasCode } from "../nav/data/problems.ts";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { useWayBack } from "../nav/way-back.tsx";
import { litellmPage } from "../providers/litellm.tsx";
import { SWITCHES } from "../providers/place-facts.ts";
import { PlaceRows } from "../providers/place-rows.tsx";
import { PLACE_NAMES } from "../providers/place-words.ts";
import type { PlaceId } from "../providers/places.ts";
import { usePlaces } from "../providers/use-places.tsx";
import { call } from "../shell/engine.ts";
import { KeyForm } from "./key-form.tsx";
import { chooseLimits, limitsChosen } from "./limits-first.ts";
import { Confirm } from "./parts/confirm.tsx";
import { announce } from "./parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "./parts/parts.tsx";
import { planRows } from "./plan-rows.tsx";
import { PriceForm } from "./price.tsx";
import {
  COMPANIES,
  type Company,
  companyOptions,
  isPlan,
  PLANS,
  yourPlan,
} from "./providers.ts";
import type { Control, Section } from "./section.ts";
import { users } from "./users.ts";

/** Whether there is a key for this provider. */
export function useKey(provider: string) {
  const ask = useCallback(
    async () => (await call("secrets.exists", { provider })).exists,
    [provider],
  );
  return useAnswer(ask);
}

/**
 * The same four as in setup, and what else can be done with each of them.
 *
 * Whoever was sent here has the way back in the address, behind what they came
 * for. The page has a link there, and once they have got it that is the one
 * thing left to do.
 */
function Keys({ rest: [wanted, ...from] }: { rest: readonly string[] }) {
  const way = useWayBack(from);
  const [isDone, setDone] = useState(false);
  const back = useRef<HTMLAnchorElement>(null);
  useEffect(() => {
    if (isDone) back.current?.focus();
  }, [isDone]);
  const { facts, state, act, rows, busy, problem } = usePlaces({
    from,
    chosen(id) {
      if (isPlan(id)) announce(`Agents can use ${yourPlan(id)} now.`);
      if (way) setDone(true);
      else toEnd(id);
    },
  });
  // A plan in use that was only signed out is all there again without a click.
  const plan = PLANS.find((plan) => SWITCHES[plan] === wanted);
  const { is, chosen } = facts[plan ?? "keys"];
  const wasAway = useRef(false);
  const hasWay = way !== undefined;
  useEffect(() => {
    if (plan === undefined || !hasWay) return;
    if (is === "away") wasAway.current = true;
    else if (is === "ready" && chosen && wasAway.current) setDone(true);
  }, [plan, hasWay, is, chosen]);
  const { litellm } = facts;
  return (
    <>
      <PlaceRows
        facts={facts}
        act={act}
        busy={busy}
        hasMain={false}
        rows={{
          ...planRows(facts, state),
          ...rows,
          keys: {
            isSaid: true,
            end: null,
            panel: (
              <>
                <div className="rows">
                  {companyOptions.map(([provider]) => (
                    <KeyRow
                      key={provider}
                      provider={provider}
                      wanted={wanted === `keys.${provider}`}
                      {...(way && { saved: () => setDone(true) })}
                    />
                  ))}
                </div>
                <p className="note">
                  Keys live in the Mac Keychain. Goober can use a key, but can't
                  show it to you again.
                  {facts.keys.is === "ready" &&
                    " A test sends one short message and costs a fraction of a cent."}
                </p>
              </>
            ),
          },
          ...((litellm.is === "ready" || "address" in litellm) && {
            litellm: {
              end: (
                <ButtonLink
                  href={placeOf.litellmFor(from)}
                  aria-label="Open LiteLLM"
                >
                  Open
                </ButtonLink>
              ),
            },
          }),
        }}
      />
      {problem !== undefined && <Problem>{problem}</Problem>}
      {way && isDone && (
        <div className="buttons">
          <ButtonLink ref={back} href={way.href} weight="main">
            Back to {way.name}
          </ButtonLink>
        </div>
      )}
    </>
  );
}

/** The button that was pressed is another one now. */
const toEnd = (id: PlaceId) =>
  requestAnimationFrame(() =>
    document
      .querySelector<HTMLElement>(`[data-place="${id}"] .place-end button`)
      ?.focus(),
  );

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
      if (!limitsChosen(limits, ["dollars"])) return;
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

/** What each plan can be looked for by, beside its name. */
const PLAN_SYNONYMS = {
  claude_plan: ["subscription", "Anthropic", "sign in with a plan"],
  chatgpt: ["subscription", "OpenAI", "sign out"],
} as const;

export const keys: Section = {
  id: "keys",
  label: "Models and keys",
  title: "Models and keys",
  lead: "Where your chat agents get their models. Coding tools in a tab of their own use their own sign-in.",
  synonyms: ["log in", "login", "sign in", "add a key", "add an API key"],
  apart: true,
  controls: [
    ...PLANS.map(
      (plan): Control => ({
        id: SWITCHES[plan],
        label: PLACE_NAMES[plan],
        kind: "choice",
        synonyms: PLAN_SYNONYMS[plan],
      }),
    ),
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
