// The icon of each kind of tab. This is the only thing that draws one, wherever
// it is: in a tab, a menu, a list or a search result. It takes the kind and
// nothing else, so no name, title or text can choose another icon.

import type { TabKind } from "@goober/protocol";
import type { ReactNode } from "react";
import { Icon } from "../../shell/icons.tsx";

/** What each kind is called, also by a screen reader. */
export const KIND_WORDS: Readonly<Record<TabKind, string>> = {
  session: "Session",
  thread: "Thread",
  plan: "Plan",
  coding_run: "Coding agent",
  terminal: "Terminal",
  file: "File",
};

const DRAWN: Readonly<Record<TabKind, ReactNode>> = {
  session: <path d="M2.500 3.500h11v7.500h-6l-3 2.500v-2.500h-2z" />,
  // A track with a branch that leaves it.
  thread: <path d="M2 4h12M5 4c2 0 1.500 7 4 7h2.500M11.500 8.800v4.400" />,
  plan: (
    <>
      <circle cx="4" cy="4" r="1.500" />
      <circle cx="4" cy="12" r="1.500" />
      <path d="M4 5.500v5M8 4h5.500M8 8h5.500M8 12h5.500" />
    </>
  ),
  // Angle brackets, and something between them that shines.
  coding_run: (
    <path d="M4.300 4.300 1.600 8l2.700 3.700M11.700 4.300 14.400 8l-2.700 3.700M8 4.600l.900 2.500 2.500.900-2.500.900L8 11.400l-.900-2.500L4.600 8l2.500-.900z" />
  ),
  terminal: (
    <>
      <rect x="2" y="3" width="12" height="10" rx="1.500" />
      <path d="M4.500 6.500 6.500 8l-2 1.500M8 10h3" />
    </>
  ),
  file: (
    <path d="M4 2.500h5.200L12 5.300v8.200H4zM9 2.500v3h3M6.200 8.500h3.600M6.200 11h3.600" />
  ),
};

/**
 * Where the kind is not said in words beside it, it is `named`, and then a
 * screen reader says it.
 */
export function KindIcon({
  kind,
  named = false,
}: {
  kind: TabKind;
  named?: boolean;
}) {
  return (
    <span
      className="kind-icon"
      data-kind={kind}
      {...(named
        ? { role: "img", "aria-label": KIND_WORDS[kind] }
        : { "aria-hidden": true })}
    >
      <Icon>{DRAWN[kind]}</Icon>
    </span>
  );
}
