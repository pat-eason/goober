// The only links in here: to a pull request and to a check. Its site is there to read
// before anybody clicks. What opens it is a real click on the link, as for every other
// one: see preload/links.ts.

import {
  createContext,
  type MouseEvent,
  type ReactNode,
  useCallback,
  useContext,
  useState,
} from "react";
import { OpenLinks } from "../../settings/parts/open-links.tsx";
import { OutIcon } from "./marks.tsx";
import { isUnusual, type Way } from "./way.ts";

const Ask = createContext<(way: Way) => void>(() => {});

/** Around everything that has such a link in it. */
export function WayQuestion({ children }: { children: ReactNode }) {
  const [asked, setAsked] = useState<{ way: Way; number: number }>();
  const ask = useCallback(
    (way: Way) =>
      setAsked((before) => ({ way, number: (before?.number ?? 0) + 1 })),
    [],
  );
  const close = (number: number) =>
    setAsked((now) => (now?.number === number ? undefined : now));
  return (
    <Ask value={ask}>
      {children}
      {asked && (
        <OpenLinks
          key={asked.number}
          links={[
            { address: asked.way.href, host: asked.way.host, opens: true },
          ]}
          close={() => close(asked.number)}
        >
          <p className="soft">
            Parts of this name are written in letters of another script, which
            can look like others. So this may not be the site that you expect.
          </p>
        </OpenLinks>
      )}
    </Ask>
  );
}

export function Out({
  way,
  className,
  children,
}: {
  way: Way;
  className: string;
  children: ReactNode;
}) {
  const ask = useContext(Ask);
  const press = (event: MouseEvent) => {
    // The right button asks for a menu, and opens nothing.
    if (!way.asks || event.button === 2) return;
    event.preventDefault();
    ask(way);
  };
  return (
    // The middle button opens a link as well, and no `click` comes from it.
    <a className={className} href={way.href} onClick={press} onAuxClick={press}>
      {children}
    </a>
  );
}

/**
 * At the end of the first line of one. It says where it leads when it is about to
 * matter. The words for whoever listens are in the link itself.
 */
export const Host = ({ way }: { way: Way }) => (
  <span className="pr-host" aria-hidden="true">
    {!isUnusual(way) && <span className="pr-host-name">{way.host}</span>}
    <OutIcon />
  </span>
);
