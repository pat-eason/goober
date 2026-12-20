import { type ReactNode, useEffect, useId, useRef } from "react";
import { keepFocus } from "../settings/parts/messages.ts";

/**
 * A question over everything else, for those that need more than one answer or
 * say more while they are open. `Confirm` is for the rest. The browser keeps the
 * keyboard inside, closes it with Escape and gives the focus back.
 */
export function Dialog({
  title,
  closed,
  children,
}: {
  title: string;
  closed: () => void;
  children: (close: () => void) => ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const id = useId();
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    // What is in it has to be read before anything is pressed.
    heading.current?.focus();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="dialog workspace-dialog"
      aria-labelledby={id}
      onClose={(event) => {
        // One inside of it can close as well.
        if (event.target !== event.currentTarget) return;
        closed();
        keepFocus();
      }}
    >
      <h2 id={id} ref={heading} tabIndex={-1}>
        {title}
      </h2>
      {children(() => dialog.current?.close())}
    </dialog>
  );
}
