// "How Goober works": what its own words mean, told with one example. It is a page to
// read. It asks the engine for nothing, so it is the same with and without it, and
// everything on it that can be pressed plays a picture or leads somewhere.

import { type ReactNode, useEffect, useRef, useState } from "react";
import { focusAfterOpening } from "../settings/parts/messages.ts";
import { ButtonLink, Page } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { go } from "../shell/routes.ts";
import type { Screen } from "../shell/screens.ts";
import { Slot } from "../shell/slots.tsx";
import { CHAPTERS, type Chapter } from "./chapters.ts";
import "./guide.css";
import {
  GUIDE,
  GUIDE_NAME,
  guideAt,
  IDEAS,
  type Idea,
  ideaAt,
  ideaOf,
} from "./ideas.ts";
import { Picture } from "./pictures/picture.tsx";

export const GuideIcon = () => (
  <Icon>
    <circle cx="8" cy="8" r="6" />
    <path d="M6.200 6.400a1.850 1.850 0 1 1 2.700 1.650c-.600.350-.900.700-.900 1.250M8 11.400h.010" />
  </Icon>
);

function Guide({ rest }: { rest: readonly string[] }) {
  const wanted = ideaAt(rest[0])?.id;
  const [isFirstVisit] = useState(() => !wasHere());
  useEffect(noteVisit, []);
  const page = useRef<HTMLDivElement>(null);
  const before = useRef(wanted);
  useEffect(() => {
    // From one idea back to all of them. When it opens, the page does this itself.
    if (before.current !== undefined && wanted === undefined) {
      page.current?.closest(".screen")?.scrollTo(0, 0);
      page.current?.querySelector("h1")?.focus();
    }
    before.current = wanted;
  }, [wanted]);
  return (
    <div className="guide" ref={page}>
      <Slot name="crumbs">{GUIDE_NAME}</Slot>
      <Page
        isWide
        title={GUIDE_NAME}
        lead="Told with one example: the cart of a shop is a cent off."
      >
        <nav className="guide-ideas" aria-label="Ideas">
          {IDEAS.map(({ id, name }) => (
            <a
              key={id}
              href={guideAt(id)}
              aria-current={id === wanted ? "true" : undefined}
            >
              {name}
            </a>
          ))}
        </nav>
        {CHAPTERS.map((chapter, index) => (
          <ChapterPart
            key={chapter.ideas[0]}
            chapter={chapter}
            wanted={wanted}
            isFirst={index === 0}
            playsByItself={index === 0 && isFirstVisit}
          />
        ))}
      </Page>
    </div>
  );
}

function ChapterPart({
  chapter,
  wanted,
  isFirst,
  playsByItself,
}: {
  chapter: Chapter;
  wanted: string | undefined;
  /** The whole way. Its picture has all of the width. */
  isFirst: boolean;
  playsByItself: boolean;
}) {
  const picture =
    "picture" in chapter ? (
      <Picture of={chapter.picture} playsByItself={playsByItself} />
    ) : (
      <div className="picture-stage" inert aria-hidden="true">
        <chapter.still />
      </div>
    );
  return (
    <div className="chapter" data-first={isFirst || undefined}>
      <div className="chapter-inside">
        <div className="chapter-ideas">
          {chapter.ideas.map((id) => (
            <IdeaPart key={id} idea={ideaOf(id)} isWanted={id === wanted}>
              {isFirst && picture}
            </IdeaPart>
          ))}
        </div>
        {!isFirst && picture}
      </div>
    </div>
  );
}

function IdeaPart({
  idea,
  isWanted,
  children,
}: {
  idea: Idea;
  isWanted: boolean;
  /** Its picture, where that comes before everything but the sentence. */
  children: ReactNode;
}) {
  const { id, name, says, example, know, place } = idea;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (!isWanted) return;
    const { current } = heading;
    focusAfterOpening(current);
    // After the page has gone to its beginning, as every page does when it opens.
    queueMicrotask(() => current?.scrollIntoView({ block: "start" }));
  }, [isWanted]);
  return (
    <section className="idea" aria-labelledby={headingOf(id)}>
      <div className="idea-top">
        <h2 ref={heading} id={headingOf(id)} tabIndex={-1}>
          {name}
        </h2>
        <p className="idea-says">
          <WithCode>{says}</WithCode>
        </p>
      </div>
      {children}
      <div className="idea-more">
        <p className="idea-example">
          <span className="note">In the example</span>
          <span>
            <WithCode>{example}</WithCode>
          </span>
        </p>
        <ul className="idea-know">
          {know.map((line) => (
            <li key={line}>
              <WithCode>{line}</WithCode>
            </li>
          ))}
        </ul>
      </div>
      <ButtonLink href={place.href}>{place.label}</ButtonLink>
    </section>
  );
}

/**
 * Its own address, so that the browser finds it too: whoever follows the same link a
 * second time goes nowhere new, and still gets back to it.
 */
const headingOf = (id: string): string => guideAt(id).slice(1);

/** What is between backticks is code. */
const WithCode = ({ children }: { children: string }) =>
  children.split("`").map((part, at) =>
    at % 2 === 1 ? (
      <code key={part} className="code">
        {part}
      </code>
    ) : (
      part
    ),
  );

// The first time ----------------------------------------------------------------------

/** That a picture has played by itself. Nothing that anybody wrote. */
const WAS_HERE = "guide.was-here";

const wasHere = (): boolean => localStorage.getItem(WAS_HERE) !== null;
const noteVisit = (): void => localStorage.setItem(WAS_HERE, "yes");

/** "How Goober works" in the menu of the app. Called once, when the page begins. */
export function listenForGuide(): void {
  window.goober.onMenu((choice) => {
    if (choice === "guide") go(GUIDE);
  });
}

export const guide: Screen = {
  id: GUIDE,
  label: GUIDE_NAME,
  icon: <GuideIcon />,
  place: "end",
  Component: Guide,
};
