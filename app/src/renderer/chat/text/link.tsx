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
import { LINK_AFTER_READING } from "../../reading/words.ts";
import { toast } from "../../settings/parts/messages.ts";
import { OpenLinks } from "../../settings/parts/open-links.tsx";

const Ask = createContext<(href: string, always: Always) => void>(() => {});

/**
 * Why every link asks, whichever sites the user has allowed. Somebody can have put
 * into a file what an agent should repeat after reading it. And a plan is written by
 * several, so that nobody knows of a link in it who had the idea.
 */
type Always = "after reading" | "in a plan" | false;
export const AlwaysAsk = createContext<Always>(false);

const LEARNS = "The site learns everything that is in this address.";

/** `href` is one that `externalAddress` gave. Without words it stands alone. */
export function Address({
  href,
  children,
}: {
  href: string;
  children?: ReactNode;
}) {
  const ask = useContext(Ask);
  const always = useContext(AlwaysAsk);
  const allowed = useSetting("links.allowed_sites");
  const open = (event: MouseEvent) => {
    // The right button asks for a menu, and nothing opens.
    if (event.button === 2) return;
    const { hostname } = new URL(href);
    // What runs on this Mac asks each time, whatever the list says.
    if (!always && allowed?.includes(hostname) && !isLoopback(hostname)) return;
    event.preventDefault();
    ask(href, always);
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
  const [asked, setAsked] = useState<{
    href: string;
    always: Always;
    number: number;
  }>();
  const ask = useCallback(
    (href: string, always: Always) =>
      setAsked((before) => ({
        href,
        always,
        number: (before?.number ?? 0) + 1,
      })),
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
          why={asked.always}
          close={() => close(asked.number)}
        />
      )}
    </Ask>
  );
}

function Question({
  href,
  why,
  close,
}: {
  href: string;
  why: Always;
  close: () => void;
}) {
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
        {why === "after reading"
          ? LINK_AFTER_READING
          : why === "in a plan"
            ? `Links in a plan always ask, because agents write in it too. ${LEARNS}`
            : `${LEARNS} An agent can have put something from your conversation into it.`}
      </p>
      {!why && !isLoopback(hostname) && (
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
