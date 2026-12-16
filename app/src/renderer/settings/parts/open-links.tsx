import {
  type MouseEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
} from "react";
import { keepFocus } from "./messages.ts";
import { Button, ButtonLink, TextField } from "./parts.tsx";

export interface Leading {
  /** The whole address, with a host in other scripts spelled out. */
  address: string;
  host: string;
  /** False for one that the app does not open, which can still be copied. */
  opens: boolean;
}

/**
 * Shows where links lead before one of them opens. Somebody else wrote them, and
 * the words around a link can say anything, so the whole address is here.
 *
 * It opens nothing itself. The browser is opened by a real click on the link in
 * here, which the preload and the main process check: see docs/SECURITY.md.
 *
 * Give each question a key of its own. A dialog tells late that it was closed,
 * and by then there can be another one.
 */
export function OpenLinks({
  links,
  children,
  opened,
  close,
}: {
  links: readonly Leading[];
  /** Who wrote them, and what to think of before opening one. */
  children?: ReactNode;
  /** One of them is being opened. */
  opened?: () => void;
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
  const leave = (event: MouseEvent) => {
    // The second half of a double click on the link outside is no answer to a
    // question that nobody has read yet.
    if (event.detail > 1) {
      event.preventDefault();
      return;
    }
    opened?.();
    // Once the click has had its effect, for which the link has to be there.
    setTimeout(() => dialog.current?.close());
  };
  const only = links.length === 1 ? links[0] : undefined;
  const open = ({ address, host, opens }: Leading) =>
    opens && (
      <ButtonLink
        weight={only ? "main" : "second"}
        href={address}
        aria-label={`Open in your browser: ${host}`}
        onClick={leave}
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
      {links.map((link) => (
        <div className="leading" key={link.address}>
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
      {children}
      <div className="buttons">
        {only && open(only)}
        <Button
          ref={cancel}
          weight="quiet"
          onClick={() => dialog.current?.close()}
        >
          {links.length === 0 ? "Close" : "Cancel"}
        </Button>
      </div>
    </dialog>
  );
}

function titleOf(links: readonly Leading[]): string {
  if (links.length === 0) return "There are no links on this screen";
  const [first] = links;
  return links.length === 1 ? `Open ${first?.host}?` : "Links on this screen";
}
