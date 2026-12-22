// The marks of a pull request and its checks. Each has a form of its own, so that
// nobody needs the colour to tell them apart, and each stands beside its word. None
// of them moves, and none is amber: nobody is waiting for the user here.

import type { PrBucket } from "@goober/protocol";
import type { ReactNode } from "react";
import { Icon } from "../../shell/icons.tsx";
import type { Outcome } from "./words.ts";

/** Two lines of work, and one of them goes back into the other. */
export const PullRequestIcon = () => (
  <Icon>
    <circle cx="4.500" cy="3.800" r="1.600" />
    <circle cx="4.500" cy="12.200" r="1.600" />
    <circle cx="11.500" cy="12.200" r="1.600" />
    <path d="M4.500 5.400v5.200M11.500 10.600V6.800a2.200 2.200 0 0 0-2.200-2.200H7.500M9 2.800 7.200 4.600 9 6.400" />
  </Icon>
);

/** Before what is behind it, and turned when that is open. */
export const FoldIcon = () => (
  <Icon>
    <path d="M6.500 4.500 10 8l-3.500 3.500" />
  </Icon>
);

/** To somewhere that is not in the app. */
export const OutIcon = () => (
  <Icon>
    <path d="M6 10 11.500 4.500M7 4.500h4.500V9" />
  </Icon>
);

/** `old` is for whatever is not known to be so now. */
export type MarkName = Outcome | "old" | "looking" | "approved" | "other";

const Ring = () => <circle cx="8" cy="8" r="6" />;

export const DRAWN: Readonly<Record<MarkName, ReactNode>> = {
  failed: (
    <>
      <Ring />
      <path d="M5.900 5.900l4.200 4.200M10.100 5.900l-4.200 4.200" />
    </>
  ),
  unknown: (
    <>
      <Ring />
      <path d="M6.300 6.500a1.700 1.700 0 1 1 2.500 1.500c-.6.3-.8.6-.8 1.100M8 11.200v.1" />
    </>
  ),
  running: (
    <>
      <Ring />
      <path d="M8 4.700a3.300 3.300 0 0 1 0 6.600z" fill="currentColor" />
    </>
  ),
  canceled: (
    <>
      <Ring />
      <path d="M3.800 12.200l8.400-8.400" />
    </>
  ),
  // From both sides, and neither gets past the other.
  conflicts: (
    <path d="M8 2.500v11M1.500 8H5M3.500 5.800 5.700 8 3.500 10.200M14.500 8H11M12.500 5.800 10.300 8l2.200 2.200" />
  ),
  changes: (
    <path d="M2.500 3.500h11v7.500H8l-3 2.500V11H2.500zM5.500 7.200h5" />
  ),
  passed: (
    <>
      <Ring />
      <path d="M5.300 8.200l1.900 1.900 3.500-3.900" />
    </>
  ),
  skipped: (
    <>
      <Ring />
      <path d="M5.500 8h5" />
    </>
  ),
  unchecked: <Ring />,
  none: <circle cx="8" cy="8" r="6" strokeDasharray="2.300 2.413" />,
  merged: (
    <>
      <circle cx="4.500" cy="3.800" r="1.600" />
      <circle cx="4.500" cy="12.200" r="1.600" />
      <circle cx="11.500" cy="9" r="1.600" />
      <path d="M4.500 5.400v5.200M4.500 5.400c0 2.500 2 3.600 5.400 3.600" />
    </>
  ),
  closed: (
    <>
      <rect x="2.500" y="2.500" width="11" height="11" rx="2" />
      <path d="M6 6l4 4M10 6l-4 4" />
    </>
  ),
  old: (
    <>
      <Ring />
      <path d="M8 4.800V8l2.200 1.500" />
    </>
  ),
  looking: <path d="M3.500 8h.1M8 8h.1M12.500 8h.1" strokeWidth="2.200" />,
  approved: <path d="M3.500 8.500l3 3 6-6.500" />,
  other: <path d="M8 8h.1" strokeWidth="3" />,
};

/** Beside the words that say the same. */
export const Mark = ({ of }: { of: MarkName }) => (
  <span className="pr-mark" data-mark={of}>
    <Icon>{DRAWN[of]}</Icon>
  </span>
);

export const MARK_OF: Readonly<Record<PrBucket, MarkName>> = {
  fail: "failed",
  unknown: "unknown",
  pending: "running",
  cancel: "canceled",
  pass: "passed",
  skipping: "skipped",
};
