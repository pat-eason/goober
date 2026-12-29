import type { ReactNode } from "react";

/** Draws on a grid of 16 by 16, in the colour of the text around it. */
export function Icon({ children }: { children: ReactNode }) {
  return (
    <svg
      className="icon"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}

export const HomeIcon = () => (
  <Icon>
    <path d="M2.500 7.500 8 3l5.500 4.500v6h-11zM6.500 13.500v-3.500h3v3.500" />
  </Icon>
);

/** A track that ends at a buffer stop. */
export const StoppedIcon = () => (
  <Icon>
    <path d="M2 8h9.500M11.500 4.500v7M14 6v4" />
  </Icon>
);

/** A track that is still being laid. */
export const ConnectingIcon = () => (
  <Icon>
    <path d="M2 8h4M8.500 8h1.500M12.500 8h1.500" />
  </Icon>
);

/** What else can be done with the thing beside it. */
export const MoreIcon = () => (
  <Icon>
    <path strokeWidth={2.2} d="M3.500 8h.010M8 8h.010M12.500 8h.010" />
  </Icon>
);

/** There is more below it, or there would be. */
export const PencilIcon = () => (
  <Icon>
    <path d="M3 13l.7-3L10.500 3.200l2.300 2.300L6 12.300z" />
  </Icon>
);

export const CheckIcon = () => (
  <Icon>
    <path d="M3.500 8.500 6.750 11.750 12.500 4.750" />
  </Icon>
);

export const DownIcon = () => (
  <Icon>
    <path d="M4.500 6.500 8 10l3.500-3.500" />
  </Icon>
);

/** Something was added and something taken away. */
export const ChangesIcon = () => (
  <Icon>
    <path d="M8 2.500v6.500M4.800 5.700h6.400M4.800 12.800h6.400" />
  </Icon>
);

/**
 * Something waits on the user. It goes beside words that say what, and only
 * this has the colour for it.
 */
export const WaitingDot = () => (
  <span className="waiting-dot" data-waiting="" aria-hidden="true" />
);

/** A track, and a branch that leaves it and ends at a buffer stop. */
export const Logo = () => (
  <svg className="logo" viewBox="0 0 22 22" fill="none" aria-hidden="true">
    <path className="logo-track" d="M2 7h18" />
    <path className="logo-branch" d="M6 7c4 0 3 8 7.500 8H16M17.500 12v6" />
  </svg>
);
