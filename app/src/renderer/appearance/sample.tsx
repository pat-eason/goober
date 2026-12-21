// A small picture of the app. It is drawn with the same tokens and arranged by
// the same attributes, so it always looks like the app does. It shows what the
// settings themselves have none of: tracks, something that waits, and code.

import { type CSSProperties, type ReactNode, useId } from "react";
import { FolderIcon, SettingsIcon } from "../nav/icons.tsx";
import { HomeIcon, WaitingDot } from "../shell/icons.tsx";
import type { ColorToken, Palette } from "../shell/tokens/palette.ts";

/** Inside of it another palette holds. */
export const inPalette = ({ colors }: Palette): CSSProperties => {
  const tokens: ColorToken[] = ["panel", "panel-edge", "track", "waiting"];
  return Object.fromEntries(
    tokens.map((token) => [`--color-${token}`, colors[token]]),
  );
};

const STRIP: [icon: ReactNode, name: string][] = [
  [<HomeIcon key="home" />, "Home"],
  [<FolderIcon key="projects" />, "Projects"],
  [<SettingsIcon key="settings" />, "Settings"],
];

export function Sample() {
  const title = useId();
  return (
    <figure className="preview" aria-labelledby={title}>
      {/* Otherwise somebody could take it for sessions of their own. */}
      <figcaption id={title} className="note">
        Preview
      </figcaption>
      <Picture />
    </figure>
  );
}

function Picture() {
  return (
    <div
      className="sample"
      role="img"
      aria-label="A small picture of Goober as it looks now"
    >
      <div className="sample-strip">
        {STRIP.map(([icon, name], at) => (
          <span key={name} className="sample-item" data-here={at === 0}>
            {icon}
            <span className="sample-name">{name}</span>
          </span>
        ))}
      </div>
      <div className="sample-work">
        <div className="sample-side">
          <span className="sample-channel">Growth</span>
          <span className="sample-row" data-here>
            Payment step
          </span>
          <span className="sample-row">Tax rounding</span>
          <span className="sample-row">Empty cart copy</span>
          <span className="sample-channel">Platform</span>
          <span className="sample-row">Webhook retries</span>
        </div>
        <div className="sample-screen">
          <span className="sample-title">One session is waiting</span>
          <Lane name="Payment step" state="waiting" />
          <Lane name="Tax rounding" state="running" />
          <Lane name="Empty cart copy" state="idle" />
          <span className="sample-end">
            <span className="sample-button">Open terminal</span>
            <span className="code">$ pnpm test checkout</span>
          </span>
        </div>
      </div>
    </div>
  );
}

function Lane({
  name,
  state,
}: {
  name: string;
  state: "waiting" | "running" | "idle";
}) {
  return (
    <span className="sample-lane" data-state={state}>
      <span>{name}</span>
      <Track>
        {state === "waiting" ? (
          <WaitingDot />
        ) : (
          <span className="sample-stop" />
        )}
      </Track>
    </span>
  );
}

/** A line that ends in what is inside. */
export const Track = ({ children }: { children: ReactNode }) => (
  <span className="sample-track">{children}</span>
);
