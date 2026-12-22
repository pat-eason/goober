// How full one agent is: a small bar and a number beside its name, and what all
// of that is once somebody wants to know.

import type { ContextReading } from "@goober/protocol";
import {
  type CSSProperties,
  type ReactNode,
  useId,
  useRef,
  useState,
} from "react";
import { placeOf } from "../nav/places.ts";
import { ButtonLink } from "../settings/parts/parts.tsx";
import {
  fullness,
  glance,
  levelOf,
  NEARLY_FULL,
  number,
  PARTS,
  shareOf,
  source,
  spoken,
  total,
} from "./words.ts";

/** Everything in it is said in words beside it. */
function Bar({ share }: { share: number }) {
  const at = { "--share": `${share}%`, "--mark": `${NEARLY_FULL}%` };
  return (
    <span
      className="context-bar"
      style={at as CSSProperties}
      aria-hidden="true"
    />
  );
}

/** Without a known window there is a number of tokens and nothing to fill. */
export function Meter({
  name,
  reading,
  where,
  project,
  children,
}: {
  /** As part of a sentence. */
  name: string;
  reading: ContextReading;
  /** The line it is about, as in "each reply in this thread". */
  where: string;
  /** Where a new session can begin. */
  project: string | undefined;
  /** Who it is, on the button. */
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const details = useRef<HTMLDivElement>(null);
  const id = useId();
  const share = shareOf(reading);
  return (
    <>
      <button
        ref={button}
        type="button"
        className="context-chip"
        data-level={levelOf(reading)}
        popoverTarget={id}
        aria-haspopup="dialog"
        aria-expanded={open}
      >
        {children}
        <span className="unseen">, </span>
        {share !== undefined && <Bar share={share} />}
        <span className="context-number">{glance(reading)}</span>
        <span className="unseen">{spoken(reading)}</span>
      </button>
      {/* The browser puts it over everything, closes it with Escape or a click
          elsewhere, and gives the focus back to the button. */}
      <div
        ref={details}
        id={id}
        popover="auto"
        role="dialog"
        aria-labelledby={`${id}-title`}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, also by keys.
        tabIndex={0}
        className="context-details"
        data-level={levelOf(reading)}
        onBeforeToggle={({ newState }) => {
          if (newState === "open") setOpen(true);
        }}
        onToggle={({ newState }) => {
          if (newState === "open") details.current?.focus();
          // Not before it is closed: the focus goes back from what is in it.
          else setOpen(false);
        }}
        onBlur={({ currentTarget, relatedTarget: to }) => {
          // It would cover what comes next. The button closes it by itself.
          if (to && to !== button.current && !currentTarget.contains(to))
            currentTarget.hidePopover();
        }}
      >
        {open && (
          <Details
            id={`${id}-title`}
            name={name}
            reading={reading}
            where={where}
            project={project}
          />
        )}
      </div>
    </>
  );
}

function Details({
  id,
  name,
  reading,
  where,
  project,
}: {
  id: string;
  name: string;
  reading: ContextReading;
  where: string;
  project: string | undefined;
}) {
  const { model, window, parts } = reading;
  const share = shareOf(reading);
  const level = levelOf(reading);
  const all = total(reading);
  return (
    <>
      <h2 id={id}>
        {name}, {fullness(reading)}
        {level === "nearly" && (
          <>
            . <span className="context-word">Nearly full</span>
          </>
        )}
      </h2>
      {share === undefined ? (
        <p className="soft">
          Goober doesn't know how much its model, <Model of={model} />, can read
          at once, so there is no percentage.
        </p>
      ) : (
        <Bar share={share} />
      )}
      <Advice name={name} level={level} known={window !== null} />
      {level !== "calm" && project !== undefined && (
        <ButtonLink href={placeOf.newSession(project)}>New session</ButtonLink>
      )}
      <p className="context-lead">
        {name} reads all of this again for each reply {where}:
      </p>
      <dl>
        {PARTS.map(({ part, label }) => (
          <div key={part}>
            <dt>{label}</dt>
            <dd>{number(parts[part])}</dd>
          </div>
        ))}
        <div className="context-total">
          <dt>{all.label}</dt>
          <dd>{all.value}</dd>
        </div>
      </dl>
      <p className="soft">
        The numbers are tokens, the pieces of words that a model reads.
        {window !== null && (
          <>
            {" "}
            This model, <Model of={model} />, can take {number(window)} at once.
          </>
        )}
      </p>
      <p className="soft">{source(name, reading, Date.now())}</p>
    </>
  );
}

const Model = ({ of }: { of: string }) => (
  // Some are called after the place that they are in.
  <bdi className="code">{of.split("/").at(-1)}</bdi>
);

/** What somebody can do about it. Nothing, as long as there is no need to. */
function Advice({
  name,
  level,
  known,
}: {
  name: string;
  level: ReturnType<typeof levelOf>;
  known: boolean;
}) {
  if (level === "over")
    return (
      <p>
        So {name} can't answer here any more. Go on in a new session, and tell
        it what matters from this one.
      </p>
    );
  if (level === "nearly")
    return (
      <p>
        A new session answers better and costs less. It starts empty, so tell it
        what matters from this one.
      </p>
    );
  if (known) return null;
  return <p>If {name} starts to forget what was said, a new session helps.</p>;
}
