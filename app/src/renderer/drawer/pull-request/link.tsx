// The only links in here: to a pull request and to a check, at the address that
// GitHub has for it. Whoever set up a check wrote that address, so it is looked at
// once more, and its site is there to read before anybody clicks. What opens it is
// a real click on the link, as for every other one: see preload/links.ts.

import type { PrLink } from "@goober/protocol";
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useState,
} from "react";
import { externalAddress } from "../../../preload/address.ts";
import { OpenLinks } from "../../settings/parts/open-links.tsx";
import { OutIcon } from "./marks.tsx";

/** As long as the engine takes one. */
const MAX_ADDRESS = 2_000;
/** Where most of them lead, so only the others say it all the time. */
const USUAL = "github.com";

export interface Way {
  href: string;
  host: string;
  /** Letters of other scripts can look like these, so it asks before. */
  asks: boolean;
}

/** Undefined for one that leads nowhere, or to something without a name. */
export function wayTo(link: PrLink | null): Way | undefined {
  if (link === null || link.address.length > MAX_ADDRESS) return undefined;
  const href = externalAddress(link.address);
  if (href === undefined) return undefined;
  const { host, hostname, port } = new URL(href);
  const parts = hostname.split(".");
  // The last part of an address in numbers is one too, and no site ends like this.
  const isNamed =
    parts.length > 1 && /^[a-z][a-z0-9-]*$/.test(parts.at(-1) ?? "");
  if (!isNamed || port !== "" || host !== link.host) return undefined;
  return { href, host, asks: parts.some((part) => part.startsWith("xn--")) };
}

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

/** Whoever hears it instead of seeing it hears where it leads. */
export const saidOf = (way: Way | undefined): string | undefined =>
  way && `opens ${way.host} in your browser`;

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
  return (
    <a
      className={className}
      href={way.href}
      onClick={(event) => {
        if (!way.asks) return;
        event.preventDefault();
        ask(way);
      }}
    >
      {children}
    </a>
  );
}

/** Where it leads is not what everybody expects, so it says that all the time. */
export const isUnusual = ({ host }: Way): boolean => host !== USUAL;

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
