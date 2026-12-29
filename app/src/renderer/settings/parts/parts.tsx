// The small parts that screens are made of. None of them knows what it is used
// for. Those that save something are in saved.tsx.

import {
  type ComponentProps,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { explainUndone } from "../../nav/data/problems.ts";
import { CheckIcon, Icon, StoppedIcon } from "../../shell/icons.tsx";
import { focusAfterOpening, toast } from "./messages.ts";
import "./parts.css";

export const PlusIcon = () => (
  <Icon>
    <path d="M8 3v10M3 8h10" />
  </Icon>
);

export const GoIcon = () => (
  <Icon>
    <path d="M6.500 4.500 10 8l-3.500 3.500" />
  </Icon>
);

/**
 * - `main`: the one thing that this screen is for. At most one is in view.
 * - `second`: everything else.
 * - `quiet`: beside another one, and less likely.
 */
export type Weight = "main" | "second" | "quiet";

const look = (weight: Weight) => `button button-${weight}`;

/**
 * While it is `busy` it keeps the focus and does nothing. A button that is
 * turned off would lose the focus, and the next Tab would start at the top.
 */
export function Button({
  weight = "second",
  busy = false,
  onClick,
  ...rest
}: ComponentProps<"button"> & { weight?: Weight; busy?: boolean }) {
  return (
    <button
      type="button"
      {...rest}
      className={look(weight)}
      aria-disabled={busy || undefined}
      onClick={(event) => {
        if (busy) event.preventDefault();
        else onClick?.(event);
      }}
    />
  );
}

export function ButtonLink({
  weight = "second",
  ...rest
}: ComponentProps<"a"> & { weight?: Weight }) {
  return <a {...rest} className={look(weight)} />;
}

/** What went wrong, next to what was done. Read out when it comes. */
export function Problem({
  id,
  children,
}: {
  id?: string | undefined;
  children: ReactNode;
}) {
  return (
    <p className="problem" role="alert" id={id}>
      <StoppedIcon />
      <span>{children}</span>
    </p>
  );
}

/**
 * Carry something out and keep what went wrong. If the user has left the screen
 * by then, the problem goes after them. `undone` says what has not happened when
 * there is one, such as "Not saved.".
 */
export function useSaving(undone = "") {
  const [problem, setProblem] = useState<string>();
  const there = useRef(false);
  useEffect(() => {
    there.current = true;
    return () => {
      there.current = false;
    };
  }, []);
  return {
    problem,
    forget: () => setProblem(undefined),
    /** True when it was done. */
    async run(job: () => Promise<unknown>): Promise<boolean> {
      setProblem(undefined);
      try {
        await job();
        return true;
      } catch (error) {
        const text = explainUndone(undone, error);
        if (there.current) setProblem(text);
        else toast({ text });
        return false;
      }
    },
  };
}

/** The same for a button, which does nothing more until it is done. */
export function useAction(undone = "") {
  const { run, ...saving } = useSaving(undone);
  const [busy, setBusy] = useState(false);
  const running = useRef(false);
  return {
    ...saving,
    busy,
    async run(job: () => Promise<unknown>): Promise<boolean> {
      // Two clicks can come before the button is drawn again.
      if (running.current) return false;
      running.current = true;
      setBusy(true);
      const done = await run(job);
      running.current = false;
      setBusy(false);
      return done;
    },
  };
}

/** What a control needs so that its label, note and problem belong to it. */
export interface Wiring {
  id: string;
  "aria-describedby"?: string;
  "aria-invalid"?: true;
}

/** The label above a control, and a note or a problem below it. */
export function Field({
  label,
  note,
  problem,
  aside = false,
  isSaved = false,
  children,
}: {
  label: ReactNode;
  note?: ReactNode;
  problem?: string | undefined;
  /** The control is short and goes to the end of the row. */
  aside?: boolean | undefined;
  /** It has been, just now. Said to a screen reader by whoever saved it. */
  isSaved?: boolean | undefined;
  children: (wiring: Wiring) => ReactNode;
}) {
  const id = useId();
  const below = `${id}-below`;
  const wiring: Wiring = { id };
  if (note !== undefined || problem !== undefined)
    wiring["aria-describedby"] = below;
  if (problem !== undefined) wiring["aria-invalid"] = true;
  return (
    <div className={aside ? "field aside" : "field"}>
      <label className="label" htmlFor={id}>
        {label}
      </label>
      {isSaved && (
        <span className="field-saved" aria-hidden="true">
          <CheckIcon />
          Saved
        </span>
      )}
      {children(wiring)}
      {problem !== undefined ? (
        <Problem id={below}>{problem}</Problem>
      ) : (
        note !== undefined && (
          <p className="note" id={below}>
            {note}
          </p>
        )
      )}
    </div>
  );
}

type Typed = Omit<
  ComponentProps<"input"> & ComponentProps<"textarea">,
  "value" | "onChange" | "ref" | "onKeyDown"
>;

export interface TextProps extends Typed {
  label: ReactNode;
  note?: ReactNode;
  problem?: string | undefined;
  value: string;
  onText: (text: string) => void;
  /** More than one makes it an area. */
  lines?: number;
  aside?: boolean | undefined;
  isSaved?: boolean | undefined;
  onKeyDown?: (event: React.KeyboardEvent<HTMLElement>) => void;
  inputRef?: React.Ref<HTMLInputElement & HTMLTextAreaElement>;
}

/** Text that the screen around it keeps. */
export function TextField({
  label,
  note,
  problem,
  value,
  onText,
  lines = 1,
  aside,
  isSaved,
  inputRef,
  ...rest
}: TextProps) {
  return (
    <Field
      label={label}
      note={note}
      problem={problem}
      aside={aside}
      isSaved={isSaved}
    >
      {(wiring) => {
        const common = {
          ...rest,
          ...wiring,
          value,
          ref: inputRef,
          // The direction comes from what is in it.
          dir: "auto",
          spellCheck: lines > 1,
        };
        return lines > 1 ? (
          <textarea
            {...common}
            rows={lines}
            className="input area"
            onChange={({ target }) => onText(target.value)}
          />
        ) : (
          <input
            autoComplete="off"
            {...common}
            type="text"
            className="input"
            onChange={({ target }) => onText(target.value)}
          />
        );
      }}
    </Field>
  );
}

/** One of a few, in a menu. */
export function Choice<T extends string>({
  label,
  note,
  problem,
  value,
  options,
  onChoose,
  ...rest
}: {
  label: ReactNode;
  note?: ReactNode;
  problem?: string | undefined;
  value: T;
  options: readonly (readonly [value: T, name: string])[];
  onChoose: (value: T) => void;
} & Omit<ComponentProps<"select">, "value" | "onChange">) {
  return (
    <Field label={label} note={note} problem={problem}>
      {(wiring) => (
        <select
          {...rest}
          {...wiring}
          className="input"
          value={value}
          onChange={({ target }) => onChoose(target.value as T)}
        >
          {options.map(([value, name]) => (
            <option key={value} value={value} dir="auto">
              {name}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}

/** What something is called, with more about it below, at the start of a row. */
export function About({ name, note }: { name: ReactNode; note?: ReactNode }) {
  return (
    <span className="about">
      <span className="about-name">{name}</span>
      {note !== undefined && <span className="note">{note}</span>}
    </span>
  );
}

/** A row with what it is about at the start and what to do at the end. */
export function Row({
  children,
  end,
}: {
  children: ReactNode;
  end?: ReactNode;
}) {
  return (
    <div className="row">
      {children}
      {end !== undefined && <div className="row-end">{end}</div>}
    </div>
  );
}

/** A part of a page, with its heading. */
export function Section({
  title,
  note,
  children,
}: {
  title: string;
  note?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section className="section" aria-labelledby={id}>
      <div>
        <h2 id={id}>{title}</h2>
        {note !== undefined && <p className="note">{note}</p>}
      </div>
      {children}
    </section>
  );
}

/**
 * A page in the middle of the screen. Its heading takes the keyboard when the
 * page opens, so a screen reader says where the user is now.
 */
export function Page({
  before,
  mark,
  title,
  lead,
  end,
  isWide = false,
  children,
}: {
  /** Above the heading, such as the way back. */
  before?: ReactNode;
  mark?: ReactNode;
  title: ReactNode;
  lead?: ReactNode;
  end?: ReactNode;
  /** For lines with several columns. */
  isWide?: boolean;
  children?: ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    // The page before this one may have been scrolled.
    heading.current?.closest(".screen")?.scrollTo(0, 0);
    // Not when the app opens, and not when something in the page has it.
    if (location.hash !== "")
      focusAfterOpening(
        heading.current,
        () => document.activeElement?.closest(".page") != null,
      );
  }, []);
  return (
    <div className="page" data-wide={isWide || undefined}>
      {before}
      <header className="page-header">
        {mark}
        <div className="page-title">
          <h1 ref={heading} tabIndex={-1}>
            {title}
          </h1>
          {lead !== undefined && <p className="soft">{lead}</p>}
        </div>
        {end}
      </header>
      {children}
    </div>
  );
}

/** Nothing here, or not any more. */
export function Empty({ children }: { children: ReactNode }) {
  return <div className="nothing">{children}</div>;
}
