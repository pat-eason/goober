import { useEffect, useId, useRef } from "react";
import { keepFocus } from "../../settings/parts/messages.ts";
import { Button, ButtonLink, TextField } from "../../settings/parts/parts.tsx";
import type { Link } from "./links.ts";

/**
 * Shows where a link leads before it opens. The text in the terminal can say
 * anything, so the whole address is here. Opening it takes a real click on a
 * link of the page: see preload/links.ts.
 */
export function LinkQuestion({
  links,
  close,
}: {
  links: readonly Link[];
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const id = useId();
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    cancel.current?.focus();
  }, []);
  const done = () => dialog.current?.close();
  const [only] = links;
  return (
    <dialog
      ref={dialog}
      className="dialog"
      aria-labelledby={id}
      onClose={() => {
        close();
        keepFocus();
      }}
    >
      <h2 id={id}>
        {links.length === 0
          ? "There are no links on this screen"
          : links.length === 1
            ? `Open ${only?.host}?`
            : "Links on this screen"}
      </h2>
      {links.length > 0 && (
        <p>
          A program printed {links.length === 1 ? "this address" : "these"}.
          Open only what you expected.
        </p>
      )}
      {links.map((link) => (
        <div className="terminal-link" key={link.address}>
          <TextField
            label={links.length === 1 ? "Address" : link.host}
            value={link.address}
            lines={2}
            readOnly
            onText={() => {}}
            note={
              link.opens
                ? undefined
                : "Goober opens only https addresses without a name in them. Copy this one if you trust it."
            }
          />
          {link.opens && (
            <ButtonLink
              weight={links.length === 1 ? "main" : "second"}
              href={link.address}
              aria-label={`Open ${link.host} in your browser`}
              onClick={done}
            >
              Open in your browser
            </ButtonLink>
          )}
        </div>
      ))}
      <div className="buttons">
        <Button ref={cancel} weight="quiet" onClick={done}>
          {links.length === 0 ? "Close" : "Cancel"}
        </Button>
      </div>
    </dialog>
  );
}
