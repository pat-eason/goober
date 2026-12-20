// A link that somebody else wrote. It always shows its address, and asks before
// it leaves the app, unless the user has said that this site need not ask.

import {
  createContext,
  type MouseEvent,
  type ReactNode,
  useCallback,
  useContext,
  useState,
} from "react";
import { isLoopback } from "../../../preload/address.ts";
import { explainUndone } from "../../nav/data/problems.ts";
import { setSiteAllowed, useSetting } from "../../nav/data/workspace.ts";
import { toast } from "../../settings/parts/messages.ts";
import { OpenLinks } from "../../settings/parts/open-links.tsx";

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
    const { hostname } = new URL(href);
    // What runs on this Mac asks each time, whatever the list says.
    if (allowed?.includes(hostname) && !isLoopback(hostname)) return;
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
  const [always, setAlways] = useState(false);
  const { host, hostname } = new URL(href);
  const opened = () => {
    if (always)
      setSiteAllowed(hostname, true).catch((error) =>
        toast({ text: explainUndone("Not remembered.", error) }),
      );
  };
  return (
    <OpenLinks
      links={[{ address: href, host, opens: true }]}
      opened={opened}
      close={close}
    >
      <p className="soft">
        The site learns everything that is in this address. An agent can have
        put something from your conversation into it.
      </p>
      {!isLoopback(hostname) && (
        <label className="always">
          <input
            type="checkbox"
            checked={always}
            onChange={({ target }) => setAlways(target.checked)}
          />
          <span>Always open links to {hostname} without asking</span>
        </label>
      )}
    </OpenLinks>
  );
}
