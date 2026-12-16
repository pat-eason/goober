// Which screen is shown. It is kept in the address, after the `#`, so going
// back, going forward and loading the page again work without any help.

import { useSyncExternalStore } from "react";

/** `#/settings/profile` is the screen `settings` with the rest `["profile"]`. */
export interface Route {
  screen: string;
  rest: readonly string[];
}

export function parseRoute(hash: string): Route {
  const [screen = "", ...rest] = hash
    .replace(/^#?\/?/, "")
    .split("/")
    .filter((part) => part !== "")
    .map(decode);
  return { screen, rest };
}

export const addressOf = (screen: string, ...rest: string[]): string =>
  `#/${[screen, ...rest].map(encodeURIComponent).join("/")}`;

export function go(screen: string, ...rest: string[]): void {
  window.location.hash = addressOf(screen, ...rest);
}

export function useRoute(): Route {
  return parseRoute(useSyncExternalStore(watch, () => window.location.hash));
}

function watch(changed: () => void): () => void {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
}

function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}
