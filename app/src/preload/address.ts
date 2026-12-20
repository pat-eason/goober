/** Longer addresses are not something a person follows. */
const MAX_ADDRESS = 2_048;

/**
 * The address to hand to the user's browser, or undefined. Only https, because
 * every other scheme can start some program, and no name or password in it,
 * because those are there to make an address look like another one.
 *
 * What it gives has no character in it that hides or reorders text, because all
 * but plain ones are written as `%..` or, in the name of a site, as `xn--`.
 */
export function externalAddress(address: string): string | undefined {
  if (address.length > MAX_ADDRESS || !URL.canParse(address)) return undefined;
  const url = new URL(address);
  if (url.protocol !== "https:" || url.username || url.password)
    return undefined;
  return url.href;
}

/** What a link has in `data-from` that a program in a terminal printed. */
export const FROM_TERMINAL = "terminal";

/**
 * Whether a host is this Mac. Give it the `hostname` of a `URL` and nothing else:
 * that has made one spelling out of all the others, such as `127.0.0.1` out of
 * `2130706433`, `0x7f.1` or full-width digits. `0.0.0.0` is none of them, though
 * a Mac takes it for one.
 */
export const isLoopback = (hostname: string): boolean =>
  /^(?:[a-z0-9_-]+\.)*localhost$/.test(hostname) ||
  /^127\.\d+\.\d+\.\d+$/.test(hostname) ||
  hostname === "[::1]";

/**
 * The same for the address of something that runs on this Mac, without
 * encryption, as servers for development do. Only for what a terminal printed.
 */
export function localAddress(address: string): string | undefined {
  if (address.length > MAX_ADDRESS || !URL.canParse(address)) return undefined;
  const url = new URL(address);
  if (url.protocol !== "http:" || url.username || url.password)
    return undefined;
  return isLoopback(url.hostname) ? url.href : undefined;
}
