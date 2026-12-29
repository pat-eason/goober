// Parts that save what they show. There is no Save button: a choice is saved
// when it is made, and a text when the user is done with it.
//
// What is refused: a choice goes back to what it was. A text stays in its field
// with the reason below, because typing it again is worse than correcting it.
// Everywhere else the old one is shown. Escape puts the old one back.

import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { announce } from "./messages.ts";
import { About, Choice, Problem, TextField, useSaving } from "./parts.tsx";

/** What a choice says when it could not be made. */
export const UNCHANGED = "Not changed.";

/**
 * Saved on Enter, when the focus leaves it, and when the screen goes away.
 * While nobody is typing it shows what is stored, also when that changes.
 */
export function SavedText({
  value: stored,
  save,
  label,
  lines = 1,
  ...rest
}: {
  value: string;
  save: (text: string) => Promise<unknown>;
  label: string;
  lines?: number;
  note?: ReactNode;
  aside?: boolean;
  placeholder?: string;
  disabled?: boolean;
  inputMode?: "numeric";
  "data-setting-id"?: string;
}) {
  /** Undefined while it is what is stored. */
  const [typed, setTyped] = useState<string>();
  /** For as long as nobody types here again. */
  const [isSaved, setSaved] = useState(false);
  const { problem, run, forget } = useSaving("Not saved.");
  const latest = useRef<string>(undefined);
  const saving = useRef<string>(undefined);

  const type = (text: string | undefined) => {
    latest.current = text;
    setTyped(text);
    setSaved(false);
    forget();
  };
  const commit = async () => {
    const text = latest.current;
    // Enter and then leaving the field are one save.
    if (text === undefined || text === saving.current) return;
    if (text === stored) return type(undefined);
    saving.current = text;
    const done = await run(() => save(text));
    saving.current = undefined;
    if (!done) return;
    announce(`${label}: saved.`);
    // Unless the user has gone on typing.
    if (latest.current !== text) return;
    type(undefined);
    setSaved(true);
  };
  const leave = useEffectEvent(() => void commit());
  useEffect(() => {
    const listener = () => leave();
    window.addEventListener("pagehide", listener);
    return () => {
      window.removeEventListener("pagehide", listener);
      leave();
    };
  }, []);

  return (
    <TextField
      {...rest}
      label={label}
      lines={lines}
      value={typed ?? stored}
      problem={problem}
      isSaved={isSaved}
      onText={type}
      onBlur={() => void commit()}
      onKeyDown={(event) => {
        // Enter also ends the choice of a character in some input methods.
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Enter" && lines === 1) void commit();
        if (event.key === "Escape") type(undefined);
      }}
    />
  );
}

/** A menu whose choice is saved. */
export function SavedChoice<T extends string>({
  save,
  ...rest
}: {
  label: string;
  note?: ReactNode;
  value: T;
  options: readonly (readonly [value: T, name: string])[];
  save: (value: T) => Promise<unknown>;
  disabled?: boolean;
  "data-setting-id"?: string;
}) {
  const { problem, run } = useSaving(UNCHANGED);
  return (
    <Choice
      {...rest}
      problem={problem}
      onChoose={(value) => void run(() => save(value))}
    />
  );
}

/** Something that is on or off. */
export function Toggle({
  name,
  note,
  on,
  save,
  before,
  end,
  ...rest
}: {
  name: ReactNode;
  note?: ReactNode;
  on: boolean;
  save: (on: boolean) => Promise<unknown>;
  /** Between the box and the name. */
  before?: ReactNode;
  /** At the end of the row, outside of the label. */
  end?: ReactNode;
  disabled?: boolean;
  "aria-describedby"?: string | undefined;
  "data-setting-id"?: string;
}) {
  const { problem, run } = useSaving(UNCHANGED);
  return (
    <div className="row toggle">
      <label>
        <input
          {...rest}
          type="checkbox"
          checked={on}
          onChange={({ target }) => {
            const { checked } = target;
            void run(() => save(checked));
          }}
        />
        {before}
        <About name={name} note={note} />
      </label>
      {end}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
