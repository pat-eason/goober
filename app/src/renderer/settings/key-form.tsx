// The field for a key. What is typed stays in it and goes from there into the
// call. It is never in the state of a component, and the field is replaced by a
// new, empty one before the call is made, whatever comes of it.

import { useEffect, useRef, useState } from "react";
import { call } from "../shell/engine.ts";
import { isWholeKey } from "./key-shape.ts";
import { Button, Problem, useAction } from "./parts/parts.tsx";
import { COMPANIES, type Company } from "./providers.ts";

export function KeyForm({
  provider,
  saved,
  cancel,
  atOnce = false,
}: {
  provider: Company;
  saved: () => void;
  cancel: () => void;
  /** Pasting all of a key saves it. Whoever wants that says so beside the field. */
  atOnce?: boolean;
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
        onPaste={(event) => {
          const { currentTarget: input, clipboardData } = event;
          const key = clipboardData.getData("text/plain").trim();
          if (!atOnce || input.value !== "" || !isWholeKey(provider, key))
            return;
          event.preventDefault();
          input.value = key;
          input.form?.requestSubmit();
        }}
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
