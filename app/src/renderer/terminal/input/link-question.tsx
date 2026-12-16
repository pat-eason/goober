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
    // Return, pressed out of habit, should not open anything.
    cancel.current?.focus();
  }, []);
  const done = () => dialog.current?.close();
  const only = links.length === 1 ? links[0] : undefined;
  const open = ({ address, host, opens }: Link) =>
    opens && (
      <ButtonLink
        weight={only ? "main" : "second"}
        href={address}
        aria-label={`Open in your browser: ${host}`}
        onClick={done}
      >
        Open in your browser
      </ButtonLink>
    );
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
      <h2 id={id}>{titleOf(links)}</h2>
      {links.length > 0 && (
        <p>
          A program printed {only ? "this address" : "these"}. Open only what
          you expected.
        </p>
      )}
      {links.map((link) => (
        <div className="terminal-link" key={link.address}>
          <TextField
            label={only ? "Address" : link.host}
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
          {!only && open(link)}
        </div>
      ))}
      <div className="buttons">
        {only && open(only)}
        <Button ref={cancel} weight="quiet" onClick={done}>
          {links.length === 0 ? "Close" : "Cancel"}
        </Button>
      </div>
    </dialog>
  );
}

function titleOf(links: readonly Link[]): string {
  if (links.length === 0) return "There are no links on this screen";
  const [first] = links;
  return links.length === 1 ? `Open ${first?.host}?` : "Links on this screen";
}
