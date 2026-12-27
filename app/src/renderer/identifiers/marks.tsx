// How a channel, a project and an agent are told apart. Each of these goes
// beside a name and says nothing by itself, so a screen reader skips it.

import { COLORS, type Color, type Icon } from "@goober/protocol";
import type { CSSProperties, ReactNode } from "react";
import { Icon as Drawing } from "../shell/icons.tsx";
import { GLYPHS } from "./glyphs.ts";
import "./identifiers.css";

/** Where it is: in a line of text, or at the top of its own page. */
type Size = "line" | "page";

/** The engine stores a name, and what it looks like depends on the palette. */
export const tint = (color: Color): CSSProperties =>
  ({ "--identity": `var(--color-identity-${color})` }) as CSSProperties;

export function Glyph({ icon }: { icon: Icon }) {
  return (
    <svg
      className="glyph"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={GLYPHS[icon]} />
    </svg>
  );
}

interface Look {
  color: Color;
  icon: Icon;
  size?: Size;
}

/** A filled tile. */
export function ChannelMark({ color, icon, size = "line" }: Look) {
  return (
    <span
      className="mark channel-mark"
      data-size={size}
      data-color={color}
      data-icon={icon}
      style={tint(color)}
      aria-hidden="true"
    >
      <Glyph icon={icon} />
    </span>
  );
}

/** The icon alone, in its colour. */
export function ProjectMark({ color, icon, size = "line" }: Look) {
  return (
    <span
      className="mark project-mark"
      data-size={size}
      data-color={color}
      data-icon={icon}
      style={tint(color)}
      aria-hidden="true"
    >
      <Glyph icon={icon} />
    </span>
  );
}

/** Not `name[0]`, which is half of an emoji. */
const firstOf = (name: string): string | undefined => {
  const [first] = new Intl.Segmenter().segment(name.trim());
  return first?.segment.toUpperCase();
};

/**
 * The first letter of a name. `place` is the agent's place in the list of all
 * agents, which never changes, and gives it a colour as channels get theirs.
 */
export function Avatar({ name, place }: { name: string; place: number }) {
  return (
    <span
      className="avatar"
      style={tint(COLORS[place % COLORS.length] as Color)}
      aria-hidden="true"
    >
      {firstOf(name) ?? "?"}
    </span>
  );
}

/**
 * The user, with the first letter of what they want to be called. It has the
 * colour of the main button, which no agent has.
 */
export function OwnAvatar({ name }: { name: string }) {
  return (
    <span className="avatar own-avatar" aria-hidden="true">
      {firstOf(name) ?? (
        <Drawing>
          <circle cx="8" cy="5.500" r="2.750" />
          <path d="M2.750 13.500c.6-2.900 2.600-4.250 5.250-4.250s4.650 1.350 5.250 4.250" />
        </Drawing>
      )}
    </span>
  );
}

/** Goober itself, in a conversation. */
export const AppAvatar = ({ children }: { children: ReactNode }) => (
  <span className="avatar app-avatar" aria-hidden="true">
    {children}
  </span>
);
