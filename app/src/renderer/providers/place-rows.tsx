// The places where agents can get their models, one below the other: what each is
// called, who pays, what was found, and one button that leads on. Setup and the
// settings show the same rows. A row is as high while Goober looks as it is
// afterwards, so nothing moves when an answer comes.

import type { ReactNode } from "react";
import { Button } from "../settings/parts/parts.tsx";
import { isPlan } from "../settings/providers.ts";
import { Icon, StoppedIcon } from "../shell/icons.tsx";
import { MakerLink } from "./maker-link.tsx";
import { SWITCHES } from "./place-facts.ts";
import {
  type Found,
  foundWords,
  PLACE_NAMES,
  paysWords,
  WAY_WORDS,
} from "./place-words.ts";
import {
  type Choice,
  choicesOf,
  type Facts,
  isMakerWay,
  mainOf,
  type PlaceId,
  type Way,
} from "./places.ts";
import "./places.css";

const Tick = () => (
  <Icon>
    <path d="M3.500 8.500 6.500 11.500 12.500 5" />
  </Icon>
);

/** The heading of a row, for what is about it. There is one list on a page. */
export const nameId = (id: PlaceId): string => `place-${id}`;

/** What the page that shows the rows puts into one of them. */
export interface InRow {
  /** Below the row, such as a sign-in. */
  panel?: ReactNode;
  /** In place of its button. Null when what is below it leads on. */
  end?: ReactNode;
  /** After its button. */
  more?: ReactNode;
  /** What was found is in the panel. */
  isSaid?: boolean;
}

export function PlaceRows({
  facts,
  act,
  busy,
  rows = {},
  hasMain = true,
}: {
  facts: Facts;
  /** The button of a place was pressed. */
  act: (id: PlaceId, way: Way) => void;
  /** What is being done now. */
  busy: PlaceId | undefined;
  rows?: Partial<Record<PlaceId, InRow | undefined>>;
  /**
   * Whether this is what the page is for. In the settings nothing stands out,
   * and the rows are there before anything is known.
   */
  hasMain?: boolean;
}) {
  const choices = choicesOf(facts);
  // What is open below a row has a button of its own, and that is the one to press.
  const isOpen = Object.values(rows).some((row) => row?.panel);
  const main = hasMain && !isOpen ? mainOf(choices) : undefined;
  const [pays, found] = [paysWords(facts), foundWords(facts)];
  // Only a program takes a moment to answer. The rest is there at once, and the
  // rows are drawn when it is.
  const isKnown =
    !hasMain ||
    choices.every(({ id, is }) => id === "claude_plan" || is !== "looking");
  return (
    <ul className="places" aria-busy={!isKnown || undefined}>
      {isKnown &&
        choices.map((choice) => (
          <PlaceRow
            key={choice.id}
            choice={choice}
            pays={pays[choice.id]}
            found={found[choice.id]}
            isMain={choice.id === main}
            busy={busy === choice.id}
            act={(way) => act(choice.id, way)}
            {...rows[choice.id]}
          />
        ))}
    </ul>
  );
}

function PlaceRow({
  choice: { id, is, way },
  pays,
  found,
  isMain,
  busy,
  act,
  panel,
  end,
  more,
  isSaid = false,
}: {
  choice: Choice;
  pays: string;
  found: Found | undefined;
  isMain: boolean;
  busy: boolean;
  act: (way: Way) => void;
} & InRow) {
  const weight = isMain ? "main" : "second";
  const button =
    way && isMakerWay(way) ? (
      <MakerLink way={way} weight={weight} />
    ) : (
      way && (
        <Button
          weight={weight}
          busy={busy}
          aria-describedby={nameId(id)}
          data-way={way}
          onClick={() => act(way)}
        >
          {WAY_WORDS[way]}
        </Button>
      )
    );
  const first = end === undefined ? button : end;
  return (
    <li
      className="card place"
      data-place={id}
      data-is={is}
      data-setting-id={isPlan(id) ? SWITCHES[id] : undefined}
      aria-labelledby={nameId(id)}
    >
      <div className="place-about">
        <h2 id={nameId(id)}>{PLACE_NAMES[id]}</h2>
        <p className="note">{pays}</p>
        {/* It is there before it says something, so that it is heard. */}
        {!isSaid && (
          <div role="status">
            {found && (
              <p className="place-found" data-soft={found.isSoft}>
                {is === "ready" && <Tick />}
                <span>{found.text}</span>
              </p>
            )}
            {found?.but !== undefined && (
              <p className="place-found" data-but="">
                <StoppedIcon />
                <span>{found.but}</span>
              </p>
            )}
          </div>
        )}
      </div>
      {(first || more) && (
        <div className="place-end">
          {first}
          {more}
        </div>
      )}
      {panel && <div className="place-panel">{panel}</div>}
    </li>
  );
}
