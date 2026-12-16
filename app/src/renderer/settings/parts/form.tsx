import { type ReactNode, useEffect, useRef, useState } from "react";
import { explain, fieldOf } from "../../nav/data/problems.ts";
import { Button, Problem } from "./parts.tsx";

/**
 * Makes something new. Nothing is made until the engine has taken all of it.
 * What it refuses is said at the field it is about, and that field gets the
 * focus. `fields` gives each field the problem it has, by the names that the
 * engine has for them.
 */
export function CreateForm({
  action,
  create,
  fields,
}: {
  /** On the button. */
  action: string;
  /** Leads away when it is done, so the form stays busy after it. */
  create: () => Promise<unknown>;
  fields: (problem: (field: string) => string | undefined) => ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ error: unknown }>();
  const form = useRef<HTMLFormElement>(null);
  const shown = new Set<string>();
  const field = fieldOf(failed?.error);

  useEffect(() => {
    // A button cannot be invalid in ARIA, so it says so in another way.
    const wrong = "[aria-invalid], [data-invalid]";
    if (failed) form.current?.querySelector<HTMLElement>(wrong)?.focus();
  }, [failed]);

  const inputs = fields((name) => {
    shown.add(name);
    return failed && name === field ? explain(failed.error) : undefined;
  });
  return (
    <form
      ref={form}
      className="stack"
      onSubmit={async (event) => {
        event.preventDefault();
        if (busy) return;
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
      {failed && !(field !== undefined && shown.has(field)) && (
        <Problem>{explain(failed.error)}</Problem>
      )}
      <div className="buttons">
        <Button type="submit" weight="main" busy={busy}>
          {action}
        </Button>
      </div>
    </form>
  );
}
