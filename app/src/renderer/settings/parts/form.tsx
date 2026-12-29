import { type ReactNode, useEffect, useRef, useState } from "react";
import { explain, fieldOf } from "../../nav/data/problems.ts";
import { focusAfterOpening } from "./messages.ts";
import { Button, ButtonLink, Problem } from "./parts.tsx";

/** What is wrong, by the names that the engine has for the fields. */
export type Problems = Readonly<Partial<Record<string, string>>>;

const NONE: Problems = {};

/** A button cannot be invalid in ARIA, so it says so in another way. */
const INVALID = "[aria-invalid], [data-invalid]";

/**
 * The first field that somebody has to type in, or the first one there is. One
 * that can stay empty has `data-optional`.
 */
export function firstEmpty(within: HTMLElement | null) {
  const fields = [
    ...(within?.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
      "input:not([type=radio], [type=checkbox]), textarea",
    ) ?? []),
  ].filter((field) => field.checkVisibility() && !field.disabled);
  return (
    fields.find(
      (field) => field.value === "" && !field.hasAttribute("data-optional"),
    ) ?? fields[0]
  );
}

/**
 * Makes something new. Nothing is made until the engine has taken all of it.
 * What is wrong is said at the field it is about, and the first of those gets
 * the focus. `fields` gives each field the problem it has.
 *
 * The engine refuses one thing at a time. So `check` says what the app can tell
 * by itself, for all fields at once, and the engine has the last word.
 *
 * It opens with the cursor in the first empty field. The form is called what the
 * page is called, so a screen reader says that before the field.
 */
export function CreateForm({
  action,
  create,
  fields,
  check = () => NONE,
  cancel,
  title,
  wrong,
}: {
  /** On the button. */
  action: string;
  /** Leads away when it is done, so the form stays busy after it. */
  create: () => Promise<unknown>;
  fields: (problem: (field: string) => string | undefined) => ReactNode;
  check?: () => Problems;
  /** The way out that makes nothing. */
  cancel?: { href: string; onClick?: () => void };
  /** As in the heading of the page. */
  title: string;
  /** What came of it the last time, for a form that opens again after that. */
  wrong?: unknown;
}) {
  const [busy, setBusy] = useState(false);
  /** Set when the button was pressed and something was wrong. */
  const [failed, setFailed] = useState<{ error?: unknown } | undefined>(
    wrong === undefined ? undefined : { error: wrong },
  );
  const form = useRef<HTMLFormElement>(null);
  const shown = new Set<string>();
  // Once something was wrong, each of them goes as soon as it is right.
  const found = failed ? check() : NONE;
  const field = fieldOf(failed?.error);

  // biome-ignore lint/correctness/useExhaustiveDependencies: when it opens, once.
  useEffect(() => {
    const invalid = form.current?.querySelector<HTMLElement>(INVALID);
    const first = firstEmpty(form.current);
    focusAfterOpening((failed && invalid) ?? first);
    // What is in it is a suggestion, so typing takes its place.
    queueMicrotask(() => {
      if (document.activeElement === first) first?.select();
    });
  }, []);
  useEffect(() => {
    if (failed) form.current?.querySelector<HTMLElement>(INVALID)?.focus();
  }, [failed]);

  const inputs = fields((name) => {
    shown.add(name);
    if (found[name] !== undefined) return found[name];
    return failed && name === field ? explain(failed.error) : undefined;
  });
  const elsewhere = Object.keys(found).filter((name) => !shown.has(name));
  return (
    <form
      ref={form}
      className="stack create-form"
      aria-label={title}
      onSubmit={async (event) => {
        event.preventDefault();
        if (busy) return;
        if (Object.keys(check()).length > 0) {
          setFailed({});
          return;
        }
        setBusy(true);
        setFailed(undefined);
        try {
          await create();
        } catch (error) {
          setFailed({ error });
          setBusy(false);
        }
      }}
    >
      {inputs}
      {elsewhere.map((name) => (
        <Problem key={name}>{found[name]}</Problem>
      ))}
      {failed?.error !== undefined &&
        !(field !== undefined && shown.has(field)) && (
          <Problem>{explain(failed.error)}</Problem>
        )}
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          {action}
        </Button>
        {cancel && (
          <ButtonLink weight="quiet" {...cancel}>
            Cancel
          </ButtonLink>
        )}
      </div>
    </form>
  );
}
