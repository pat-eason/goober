import { type ReactNode, useEffect, useId, useRef } from "react";
import { keepFocus } from "./messages.ts";
import { Button, Problem, useAction } from "./parts.tsx";

/**
 * Asks before something that cannot be undone. `children` say what goes and
 * what stays. The browser keeps the keyboard inside, closes it with Escape and
 * gives the focus back to what opened it.
 */
export function Confirm({
  title,
  action,
  run: job,
  isAsking = false,
  close,
  children,
}: {
  title: string;
  /** On the button, so it says what happens and not "OK". */
  action: string;
  run: () => Promise<unknown>;
  /** What goes and what stays isn't known yet, so nobody can say yes to it. */
  isAsking?: boolean;
  /** It is closed, whether or not it was done. */
  close: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const { busy, problem, run } = useAction();
  const id = useId();
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    // Enter should not delete anything by itself.
    cancel.current?.focus();
  }, []);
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
      <h2 id={id}>{title}</h2>
      {children}
      {problem !== undefined && <Problem>{problem}</Problem>}
      <div className="buttons">
        <Button
          weight="main"
          busy={busy || isAsking}
          onClick={async () => {
            if (await run(job)) dialog.current?.close();
          }}
        >
          {action}
        </Button>
        <Button
          ref={cancel}
          weight="quiet"
          onClick={() => dialog.current?.close()}
        >
          Cancel
        </Button>
      </div>
    </dialog>
  );
}
