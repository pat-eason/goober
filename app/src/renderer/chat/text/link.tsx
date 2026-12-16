// A link that somebody else wrote. It always shows its address, and asks before
// it leaves the app, unless the user has said that this site need not ask.
//
// The question only decides whether the link in it is clicked. What opens the
// browser is that click, which the preload and the main process check: see
// docs/SECURITY.md.

import {
  createContext,
  type MouseEvent,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { explainUndone } from "../../nav/data/problems.ts";
import { setSiteAllowed, useSetting } from "../../nav/data/workspace.ts";
import { toast } from "../../settings/parts/messages.ts";
import { Button, ButtonLink } from "../../settings/parts/parts.tsx";

const Ask = createContext<(href: string) => void>(() => {});

/** `href` is one that `externalAddress` gave. Without words it stands alone. */
export function Address({
  href,
  children,
}: {
  href: string;
  children?: ReactNode;
}) {
  const ask = useContext(Ask);
  const allowed = useSetting("links.allowed_sites");
  const open = (event: MouseEvent) => {
    // The right button asks for a menu, and nothing opens.
    if (event.button === 2) return;
    if (allowed?.includes(new URL(href).hostname)) return;
    event.preventDefault();
    ask(href);
  };
  return (
    <a className="link" href={href} onClick={open} onAuxClick={open}>
      {children}
      {children !== undefined && " "}
      <span className="address">{href}</span>
    </a>
  );
}

/** Around everything that can have such a link in it. */
export function LinkQuestion({ children }: { children: ReactNode }) {
  const [asked, setAsked] = useState<{ href: string; number: number }>();
  const ask = useCallback(
    (href: string) =>
      setAsked((before) => ({ href, number: (before?.number ?? 0) + 1 })),
    [],
  );
  // A dialog tells late that it was closed. By then there can be another one.
  const close = (number: number) =>
    setAsked((now) => (now?.number === number ? undefined : now));
  return (
    <Ask value={ask}>
      {children}
      {asked && (
        <Question
          key={asked.number}
          href={asked.href}
          close={() => close(asked.number)}
        />
      )}
    </Ask>
  );
}

function Question({ href, close }: { href: string; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const [always, setAlways] = useState(false);
  const id = useId();
  const { hostname } = new URL(href);
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    // Enter should not open anything by itself.
    cancel.current?.focus();
  }, []);
  const leave = (event: MouseEvent) => {
    // The second half of a double click on the link is no answer to a question
    // that nobody has read yet.
    if (event.detail > 1) {
      event.preventDefault();
      return;
    }
    if (always)
      setSiteAllowed(hostname, true).catch((error) =>
        toast({ text: explainUndone("Not remembered.", error) }),
      );
    // Once the click has had its effect, for which the link has to be there.
    setTimeout(() => dialog.current?.close());
  };
  return (
    <dialog
      ref={dialog}
      className="dialog"
      aria-labelledby={id}
      onClose={close}
    >
      <h2 id={id}>Open this in your browser?</h2>
      <p className="link-target">
        <strong>{hostname}</strong>
        <span className="code">{href}</span>
      </p>
      <p className="soft">
        The site learns everything that is in this address. An agent can have
        put something from your conversation into it.
      </p>
      <label className="always">
        <input
          type="checkbox"
          checked={always}
          onChange={({ target }) => setAlways(target.checked)}
        />
        <span>Always open links to {hostname} without asking</span>
      </label>
      <div className="buttons">
        <ButtonLink weight="main" href={href} onClick={leave}>
          Open
        </ButtonLink>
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
