// One coding tool in the settings: whether it is there, where, whether Goober can
// start it, and the one thing to do next. All of it has the same place in every
// state, so that nothing moves when the answer comes.

import type { CodingToolHooks } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import type { Answer } from "../nav/data/answer.ts";
import { Refusal } from "../nav/data/problems.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { announce } from "../settings/parts/messages.ts";
import {
  Button,
  ButtonLink,
  TextField,
  useAction,
} from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { unhidden } from "../shell/hidden.ts";
import { type Look, lookAgain } from "./found.ts";
import { useHooks } from "./hooks.ts";
import { MAKERS, nameOf, PROGRAMS, type Runnable } from "./names.ts";
import { nextWords, placeWords } from "./words.ts";
import "./tools.css";

/** The path to a program. Nothing in it is hidden, because Goober starts it. */
const PathTo = ({ of }: { of: string }) => (
  <bdi className="code tool-path" dir="ltr">
    {unhidden(of, "")}
  </bdi>
);

export function ToolCard({
  tool,
  look,
  wanted,
  choice,
}: {
  tool: Runnable;
  look: Look;
  /** The user came to say where it is. */
  wanted: boolean;
  /** At the end of its first line. */
  choice: ReactNode;
}) {
  const id = useId();
  const own = useSetting(`tools.${tool}.path`) ?? null;
  const hooks = useHooks(tool);
  const { found } = look;
  const name = nameOf(tool);
  const is = found?.is;
  const there = found !== undefined && "version" in found ? found : undefined;
  return (
    <section
      className="tool"
      aria-labelledby={id}
      data-tool={tool}
      data-found={is ?? "asking"}
    >
      <div className="tool-head">
        <h2 id={id}>{name}</h2>
        {there && <span className="code soft">{there.version}</span>}
        {choice}
      </div>
      <dl className="tool-rows">
        <dt>Where</dt>
        <dd>
          {there?.path ? <PathTo of={there.path} /> : placeWords(found)}
          {there?.at_path && <span className="soft">, the path you gave</span>}
          {is === "missing" && own !== null && (
            <>
              , and also not at <PathTo of={own} />
            </>
          )}
        </dd>
        <dt>{is === "ready" ? "Reporting" : found && "Next step"}</dt>
        <dd>
          {is === "ready"
            ? reportWords(hooks)
            : nextWords(tool, look, own !== null)}
        </dd>
      </dl>
      {own !== null && there?.at_path === false && (
        <p className="note">
          You also gave a path, <PathTo of={own} />. Goober uses it only when
          your terminal doesn't find {name}.
        </p>
      )}
      {wanted && is === "ready" && own === null && (
        <p className="note">
          Your terminal finds {name}, so Goober needs no path from you.
        </p>
      )}
      <PathPart tool={tool} look={look} own={own} wanted={wanted}>
        {is === "ready" && needsTrust(hooks) && (
          <ButtonLink href={placeOf.toolReports()}>
            {hasReported(hooks) ? "About reporting" : "Turn on reporting"}
          </ButtonLink>
        )}
      </PathPart>
    </section>
  );
}

type Hooks = Answer<CodingToolHooks>;

const needsTrust = (hooks: Hooks): boolean =>
  hooks.state === "answered" && hooks.value.to_trust.length > 0;

const hasReported = (hooks: Hooks): boolean =>
  hooks.state === "answered" && hooks.value.last_run_reported === true;

/** Whether it tells what it does. Only what Goober has seen counts. */
function reportWords(hooks: Hooks): string {
  if (hooks.state === "asking") return "";
  if (hooks.state === "failed") return hooks.problem;
  if (!needsTrust(hooks) || hasReported(hooks))
    return "On. Goober sees when it works, needs you or is done.";
  return hooks.value.last_run_reported === null
    ? "Not yet. You allow it once, in the tool. Until then Goober only knows that it's running."
    : "Your last run reported nothing. Goober only knew that it was running.";
}

/** The buttons, or the field for the path in their place. */
function PathPart({
  tool,
  look: { found },
  own,
  wanted,
  children,
}: {
  tool: Runnable;
  look: Look;
  own: string | null;
  wanted: boolean;
  /** What comes before the buttons. */
  children: ReactNode;
}) {
  const name = nameOf(tool);
  /** Undefined until the user has pressed something here. */
  const [pressed, setEditing] = useState<boolean>();
  const part = useRef<HTMLDivElement>(null);
  const ready = found?.is === "ready";
  const missing = found?.is === "missing";
  const editing =
    pressed ?? (wanted && found !== undefined && (!ready || own !== null));
  const toPath =
    own === null
      ? "Say where it is"
      : missing
        ? "Correct the path"
        : "Change the path";

  /** To where the buttons are again, once what had the focus is gone. */
  const toButtons = () =>
    requestAnimationFrame(() =>
      part.current?.querySelector<HTMLElement>("button")?.focus(),
    );
  const look = async () => {
    const found = await lookAgain(tool);
    if (found !== undefined)
      announce(
        "version" in found
          ? `${name} ${found.version} was found.`
          : `${name}: ${placeWords(found)}.`,
      );
  };
  const setPath = async (path?: string) => {
    const params = path === undefined ? { tool } : { tool, path };
    await call("coding_tool.set_path", params);
    void look();
  };

  return (
    <div ref={part} data-setting-id={`tools.${tool}.path`}>
      {editing ? (
        <PathForm
          tool={tool}
          own={own}
          save={setPath}
          close={() => {
            setEditing(false);
            toButtons();
          }}
        />
      ) : (
        <div className="buttons">
          {children}
          {missing && (
            <ButtonLink
              href={MAKERS[tool]}
              title={MAKERS[tool]}
              aria-label={`How to install it: ${name}, on ${new URL(MAKERS[tool]).host}`}
            >
              How to install it
            </ButtonLink>
          )}
          {(missing || (own !== null && found !== undefined)) && (
            <Button
              aria-label={`${toPath}: ${name}`}
              onClick={() => setEditing(true)}
            >
              {toPath}
            </Button>
          )}
          {/* At the end, where it stays. If the others came before it, one of
              them would be under the pointer of whoever presses it twice. */}
          <div className="tool-again">
            <Button
              // Where nothing else can be done here, it is the next step.
              weight={
                found === undefined || ready || missing ? "quiet" : "second"
              }
              busy={found === undefined}
              aria-label={`Check again: ${name}`}
              onClick={() => void look()}
            >
              Check again
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * Not saved by leaving it, as other fields are: what is at this path is a
 * program, and Goober starts it as soon as it has the path.
 */
function PathForm({
  tool,
  own,
  save,
  close,
}: {
  tool: Runnable;
  own: string | null;
  /** Without a path, Goober forgets the one it has. */
  save: (path?: string) => Promise<void>;
  close: () => void;
}) {
  const form = useRef<HTMLFormElement>(null);
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const help = useId();
  const [text, setText] = useState(own ?? "");
  const { busy, problem, run, forget } = useAction("Not saved.");
  useEffect(() => field.current?.focus(), []);
  // In a small window the buttons, or why the path was refused, would be below
  // the edge.
  // biome-ignore lint/correctness/useExhaustiveDependencies: with each problem.
  useEffect(() => {
    form.current?.scrollIntoView({ block: "nearest" });
  }, [problem]);
  const program = PROGRAMS[tool];
  return (
    <form
      ref={form}
      className="tool-form"
      onSubmit={async (event) => {
        event.preventDefault();
        const path = text.trim();
        const done = await run(async () => {
          // Without one the engine would forget the path that there is.
          if (path === "") throw new Refusal("Enter the path first.");
          await save(path);
        });
        if (done) close();
        else field.current?.focus();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") close();
      }}
    >
      {/* Not below the field, where a problem would take its place. */}
      <p className="note" id={help}>
        In a terminal where it works, type{" "}
        <span className="code">which {program}</span>, and put the answer here.
        Goober then runs that program.
      </p>
      <TextField
        inputRef={field}
        label={`Where ${nameOf(tool)} is`}
        placeholder={`/path/to/${program}`}
        aria-details={help}
        value={text}
        problem={problem}
        onText={(text) => {
          forget();
          setText(text);
        }}
      />
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          Use this path
        </Button>
        {own !== null && (
          <Button
            busy={busy}
            onClick={async () => {
              if (await run(() => save())) close();
            }}
          >
            Forget this path
          </Button>
        )}
        <Button weight="quiet" onClick={close}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
