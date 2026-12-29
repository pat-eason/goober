// The character of the assistant. It goes beside words that say the same as its face,
// so a screen reader skips it.
//
// It stands still. It hops by one pixel only while the assistant works, and never where
// the user wants less motion.

import type { Color } from "@goober/protocol";
import { tint } from "../identifiers/marks.tsx";
import {
  type CharacterName,
  drawingOf,
  faceOf,
  type Mood,
  PIXELS,
  pathOf,
} from "./drawings.ts";
import "./tokens/character.css";

export function Character({
  name = "peanut",
  color = "sand",
  mood = "awake",
  times = 3,
  works = false,
}: {
  name?: CharacterName;
  color?: Color;
  mood?: Mood;
  /** How large a pixel of it is. A whole number, or its edges would be uneven. */
  times?: 1 | 2 | 3 | 4 | 5 | 6;
  /** The assistant is doing something right now. */
  works?: boolean;
}) {
  const size = PIXELS * times;
  return (
    <span
      className="character"
      style={{ ...tint(color), inlineSize: size, blockSize: size }}
      data-character={name}
      data-mood={mood}
      data-works={works || undefined}
      aria-hidden="true"
    >
      {works && <Steam />}
      <svg
        className="character-it"
        viewBox={`0 0 ${PIXELS} ${PIXELS}`}
        width={size}
        height={size}
        shapeRendering="crispEdges"
        aria-hidden="true"
      >
        {drawingOf(name).map(({ part, path }) => (
          <path key={part} data-part={part} d={path} />
        ))}
        <path data-part="face" d={pathOf(faceOf(name, mood))} />
      </svg>
    </span>
  );
}

/** Three puffs, one after the other. */
const Steam = () => (
  <span className="character-steam">
    <i />
    <i />
    <i />
  </span>
);
