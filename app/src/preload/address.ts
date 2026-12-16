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
