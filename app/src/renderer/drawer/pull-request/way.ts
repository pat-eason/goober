// Where a pull request or a check leads, at the address that GitHub has for it.
// Whoever set up a check wrote that address, so it is looked at once more here.

import type { PrLink } from "@goober/protocol";
import { externalAddress } from "../../../preload/address.ts";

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

/** Whoever hears it instead of seeing it hears where it leads. */
export const saidOf = (way: Way | undefined): string | undefined =>
  way && `opens ${way.host} in your browser`;

/** Where it leads is not what everybody expects, so it says that all the time. */
export const isUnusual = ({ host }: Way): boolean => host !== USUAL;
