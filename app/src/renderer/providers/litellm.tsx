// The user's LiteLLM: where it is, its key, and which of its models agents use.
//
// A key is for one address. So the field for it is there only once the engine has
// said that exactly this address can be used, and another address makes another
// field. What somebody has typed for one can't be sent to the other.

import type { LiteLlmModels, LiteLlmSetup } from "@goober/protocol";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { useSetting } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { Confirm } from "../settings/parts/confirm.tsx";
import { announce } from "../settings/parts/messages.ts";
import {
  About,
  Button,
  ButtonLink,
  Field,
  Problem,
  Row,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import type { SubPage } from "../settings/section.ts";
import { call } from "../shell/engine.ts";
import { useAsking } from "./asking.ts";
import {
  type Checked,
  explainLiteLlm,
  useChecked,
  useModels,
  usePlace,
  useSetup,
} from "./data.ts";
import { Models } from "./models.tsx";
import "./providers.css";

const count = (models: number) =>
  models === 1 ? "1 model" : `${models} models`;

/** With http nobody proves who answers. docs/SECURITY.md has the same words. */
const ANYBODY =
  "Any program on this Mac that answers at this address gets your key and messages.";

/** In the list of where models come from. `from` is the way back from there. */
export function LiteLlmRow({ from }: { from: readonly string[] }) {
  const place = usePlace();
  const models = useModels();
  return (
    <Row
      end={
        <>
          <span className="soft">
            {place ? count(models.length) : "Not set up"}
          </span>
          <ButtonLink href={placeOf.litellmFor(from)} aria-label="Open LiteLLM">
            Open
          </ButtonLink>
        </>
      }
    >
      <About
        name="LiteLLM"
        note={`Models through a LiteLLM you run yourself.${place ? ` Set up at ${place}.` : ""}`}
      />
    </Row>
  );
}

function LiteLlm() {
  const { setup, problem, put } = useSetup();
  const address = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const [typed, setTyped] = useState<string>();
  const checked = useChecked(typed);
  const [answered, setFound] = useState<LiteLlmModels>();
  // An answer can come late, from where Goober asked before.
  const found =
    answered?.address === setup?.place?.address ? answered : undefined;
  // Until the engine has said whether there is a key, the field is all there is.
  const stored = useSetting("litellm.address") ?? "";
  const place = setup?.place ?? null;
  const next = setup && checked?.place;
  // The same address, written another way, is no other address.
  const isHere =
    place !== null && (typed === undefined || next?.address === place.address);
  const shown = isHere ? place : next;
  const goBack = () => {
    setTyped(undefined);
    address.current?.focus();
  };
  return (
    <>
      <div className="stack">
        <Address
          inputRef={address}
          typed={typed ?? (setup ? (place?.address ?? "") : stored)}
          place={shown ?? undefined}
          problem={checked?.problem}
          onText={setTyped}
          onBlur={() => {
            if (isHere || typed?.trim() === "") setTyped(undefined);
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape") setTyped(undefined);
          }}
        />
        <div data-setting-id="litellm.auth" className="stack">
          {setup && isHere ? (
            <KeyHere
              key={place.address}
              setup={setup}
              changed={put}
              found={found}
              setFound={setFound}
            />
          ) : (
            next && (
              <KeyForm
                key={next.address}
                address={next.address}
                label="Key for this address"
                action="Save the address and key"
                note={<NewAddress setup={setup} />}
                saved={(setup) => {
                  put(setup);
                  setFound(undefined);
                  setTyped(undefined);
                  announce("Address saved.");
                  address.current?.focus();
                }}
              >
                {place && (
                  <Button weight="quiet" onClick={goBack}>
                    Go back to {place.short}
                  </Button>
                )}
              </KeyForm>
            )
          )}
        </div>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
      <WhereItGoes
        shown={shown?.short}
        place={place?.short}
        checked={checked}
      />
      <div data-setting-id="litellm.models">
        {isHere && <Models found={found} ask={setFound} />}
      </div>
      {isHere && (
        <Stop
          short={place.short}
          stopped={(setup) => {
            put(setup);
            setTyped(undefined);
            // The question and its button are gone with the address.
            requestAnimationFrame(() => address.current?.focus());
          }}
        />
      )}
    </>
  );
}

function Address({
  typed,
  place,
  problem,
  ...rest
}: {
  typed: string;
  place?: LiteLlmSetup["place"] | undefined;
  problem?: string | undefined;
  onText: (text: string) => void;
  onBlur?: () => void;
  onKeyDown?: (event: React.KeyboardEvent<HTMLElement>) => void;
  inputRef?: React.Ref<HTMLInputElement & HTMLTextAreaElement>;
}) {
  return (
    <TextField
      {...rest}
      label="Address"
      data-setting-id="litellm.address"
      placeholder="http://localhost:4000"
      value={typed}
      problem={problem}
      note={
        place ? (
          <>
            {place.address !== typed.trim() && (
              <>
                Goober uses <span className="code">{place.address}</span>.{" "}
              </>
            )}
            {place.on_this_mac
              ? "On this Mac."
              : "Not on this Mac. The connection is encrypted."}
            {!place.encrypted && ` ${ANYBODY}`}
          </>
        ) : typed.trim() === "" ? (
          "Where your LiteLLM runs. Goober sends nothing to it before you have saved this."
        ) : undefined
      }
    />
  );
}

/** Why there has to be a word about a key, and what becomes of the one before. */
function NewAddress({ setup: { place, key } }: { setup: LiteLlmSetup }) {
  if (place === null) return "Goober keeps it in the Mac Keychain.";
  const why =
    key === "kept"
      ? `This is a new address, so enter its key. The key for ${place.short} was not sent here, and Goober deletes it when you save.`
      : "This is a new address, so enter its key, or say that it needs none.";
  // A name of a model can stand for another one at another address.
  return `${why} The models you chose and their prices stay as they are, so check them afterward.`;
}

function WhereItGoes({
  shown,
  place,
  checked,
}: {
  /** The address that is in the field, if it is one. */
  shown: string | undefined;
  /** The one that is in use. */
  place: string | undefined;
  checked: Checked | undefined;
}) {
  const text = shown
    ? `What an agent reads goes to ${shown}, and from there to whichever company LiteLLM asks.`
    : checked?.problem !== undefined
      ? `Nothing is saved or sent yet.${place ? ` Goober still uses ${place}.` : ""}`
      : undefined;
  return text === undefined ? null : <p className="where-it-goes">{text}</p>;
}

/**
 * Takes a key for one address. Like everywhere else it is in no state: it goes
 * from its field into the call, and the field is replaced by an empty one first.
 */
function KeyForm({
  address,
  label,
  action,
  note,
  saved,
  focus = false,
  children,
}: {
  address: string;
  label: string;
  action: string;
  note: ReactNode;
  saved: (setup: LiteLlmSetup) => void;
  /** Somebody has just asked for the field. */
  focus?: boolean;
  children?: ReactNode;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [round, setRound] = useState(0);
  const { busy, problem, run } = useAction("Not saved.");
  useEffect(() => {
    if (focus || round > 0) field.current?.focus();
  }, [focus, round]);
  const [pasted, setPasted] = useState(false);
  const save = (how: { key: string } | { no_key: true }) => {
    setPasted("key" in how);
    return run(async () =>
      saved(await call("litellm.set", { address, ...how })),
    );
  };
  return (
    <form
      className="stack litellm-key"
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || field.current === null) return;
        const key = field.current.value.trim();
        field.current.value = "";
        setRound(round + 1);
        void save({ key });
      }}
    >
      <Field
        label={label}
        note={note}
        problem={
          problem && pasted
            ? `${problem} The field is empty again, so paste the key once more.`
            : problem
        }
      >
        {(wiring) => (
          <input
            {...wiring}
            key={round}
            ref={field}
            className="input"
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder="Paste the key"
          />
        )}
      </Field>
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          {action}
        </Button>
        <Button
          weight="quiet"
          busy={busy}
          onClick={() => void save({ no_key: true })}
        >
          It needs no key
        </Button>
        {children}
      </div>
    </form>
  );
}

const KEY_NOTES = {
  kept: "In the Keychain, for this address only",
  not_needed: "You said that it needs none",
  missing: "There is none for this address, so nothing is sent there",
} as const;

/** The key of the address in use, and a way to find out whether it works. */
function KeyHere({
  setup: { place, key },
  changed,
  found,
  setFound,
}: {
  setup: LiteLlmSetup;
  changed: (setup: LiteLlmSetup) => void;
  found: LiteLlmModels | undefined;
  setFound: (found: LiteLlmModels | undefined) => void;
}) {
  const [editing, setEditing] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  const { busy, problem, ask } = useAsking(setFound);
  const toButtons = () =>
    requestAnimationFrame(() =>
      row.current?.querySelector<HTMLElement>("button")?.focus(),
    );
  if (place === null || key === null) return null;
  const refused = found?.problem?.code;
  if (editing)
    return (
      <KeyForm
        focus
        address={place.address}
        label="Key for this address"
        action="Save key"
        note={`It replaces what is there for ${place.short}.`}
        saved={(setup) => {
          changed(setup);
          setFound(undefined);
          setEditing(false);
          announce("Key saved.");
          toButtons();
        }}
      >
        <Button
          weight="quiet"
          onClick={() => {
            setEditing(false);
            toButtons();
          }}
        >
          Cancel
        </Button>
      </KeyForm>
    );
  return (
    <div className="litellm-key-row" ref={row}>
      <span className="about">
        <span className="label">Key</span>
        <span>{KEY_NOTES[key]}</span>
      </span>
      <div className="row-end">
        <span
          role="status"
          className={found && !refused && !busy ? "works" : "soft"}
        >
          {busy
            ? "Testing"
            : found && !refused
              ? `It works, ${count(found.models.length)} there`
              : ""}
        </span>
        {key !== "missing" && (
          <Button busy={busy} aria-label="Test LiteLLM" onClick={ask}>
            Test
          </Button>
        )}
        <Button
          weight={key === "missing" ? "second" : "quiet"}
          aria-label={
            key === "kept" ? "Replace the key for LiteLLM" : undefined
          }
          onClick={() => setEditing(true)}
        >
          {key === "kept" ? "Replace" : "Enter a key"}
        </Button>
      </div>
      {refused !== undefined && !busy && (
        <Problem>{explainLiteLlm(refused)}</Problem>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}

function Stop({
  stopped,
  short,
}: {
  stopped: (setup: LiteLlmSetup) => void;
  short: string;
}) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <div className="buttons">
        <Button weight="quiet" onClick={() => setAsking(true)}>
          Stop using LiteLLM
        </Button>
      </div>
      {asking && (
        <Confirm
          title="Stop using LiteLLM?"
          action="Stop using it"
          run={async () => {
            stopped(await call("litellm.remove", {}));
            announce("Goober doesn't use LiteLLM any more.");
          }}
          close={() => setAsking(false)}
        >
          <p>
            Goober forgets {short} and deletes its key from the Mac Keychain.
            Agents whose model comes from there can't answer until you enter an
            address again.
          </p>
          <p className="soft">
            Your LiteLLM goes on running, and the key goes on working there. The
            models you chose and their prices stay here.
          </p>
        </Confirm>
      )}
    </>
  );
}

export const litellmPage: SubPage = {
  id: "litellm",
  title: "LiteLLM",
  lead: "Goober sends messages to the LiteLLM you run, and it passes them on.",
  Component: LiteLlm,
};
