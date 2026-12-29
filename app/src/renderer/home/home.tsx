// Where the app opens, and where "New session" leads. If something waits for the
// user, Home begins with that. Otherwise it is a picture and a greeting for this
// time of day, and the picture stays away while something runs. The message box that
// begins a session is always in view. Below it is the work in every project, and
// then what asks for nothing now.

import { type ReactNode, useEffect, useState } from "react";
import { useLook } from "../appearance/look.tsx";
import { useDraft } from "../chat/data/talk.ts";
import { written } from "../identifiers/names.tsx";
import { NotCounted } from "../inbox/below.tsx";
import { Waiting } from "../inbox/list.tsx";
import { useList } from "../inbox/view.ts";
import { useAll, usePhase, useProfile } from "../nav/data/workspace.ts";
import { Ready } from "../nav/ready.tsx";
import { Trail } from "../nav/trail.tsx";
import { useSetup } from "../setup/data.ts";
import { GoOn } from "../setup/go-on.tsx";
import { SetupLeft, SetupNote } from "../setup/left.tsx";
import { FirstLimits } from "../setup/limits.tsx";
import { FirstModels } from "../setup/models.tsx";
import { HomeIcon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { useIsBusy, YourWork } from "../work/your-work.tsx";
import { greetingFor, pictureFor } from "./day.ts";
import "./home.css";
import { NEW } from "./new-session.ts";
import { HomePicture } from "./picture.tsx";
import { Start } from "./start.tsx";
import { WithTool } from "./with-tool.tsx";

export function StartScreen({
  name,
  project,
}: {
  /** In the top bar. */
  name: string;
  /** The one that the user comes from. */
  project?: string | undefined;
}) {
  // Whoever is looking at it at noon keeps the picture of the morning.
  const [opened] = useState(() => new Date());
  const { "look.home_scene": scene, "look.home_animate": animate } = useLook();
  const picture = pictureFor(opened, scene);
  const isQuiet = useIsQuiet();
  const isWriting = useDraft(NEW) !== "";
  const { call_me, name: full } = useProfile();
  const who = written(call_me) || written(full);
  const [before, after] = greetingFor(opened);
  const greeting = (
    <>
      {before}
      {who !== "" && (
        <>
          , <bdi>{who}</bdi>
        </>
      )}
      {after}
    </>
  );
  return (
    <>
      <Trail parts={[{ name }]} />
      <div className="home">
        {/* Not to be seen beside a list of what waits, or of what runs. */}
        {isQuiet && picture && (
          <HomePicture
            picture={picture}
            animate={animate}
            isStill={isWriting}
          />
        )}
        {usePhase() !== "ready" ? (
          // The app opens here, also when its engine doesn't.
          <section className="home-card">
            <h1 className="home-greeting">{greeting}</h1>
            <Ready>{null}</Ready>
          </section>
        ) : isQuiet === undefined ? (
          <Coming greeting={greeting} />
        ) : name === "Home" ? (
          <Begin who={who} greeting={greeting} />
        ) : (
          <>
            <Start wanted={project} greeting={greeting} />
            <Below />
          </>
        )}
      </div>
    </>
  );
}

/** An answer takes a few milliseconds. This is for one that never comes. */
const LONGEST_MS = 2_000;

/**
 * Whether there is room for the picture. It is above everything else, so nothing is
 * drawn before that is known, and it doesn't come later.
 */
function useIsQuiet(): boolean | undefined {
  const isBusy = useIsBusy();
  const isReady = usePhase() === "ready";
  const [isLate, setLate] = useState(false);
  const isKnown = isBusy !== undefined;
  useEffect(() => {
    if (!isReady || isKnown) return undefined;
    const timer = setTimeout(() => setLate(true), LONGEST_MS);
    return () => clearTimeout(timer);
  }, [isReady, isKnown]);
  if (isLate) return false;
  return isKnown ? !isBusy : undefined;
}

/** In place of all of it, for the moment until it is known what there is. */
const Coming = ({ greeting }: { greeting: ReactNode }) => (
  <section className="home-card home-coming" aria-busy="true">
    <h1 className="home-greeting">{greeting}</h1>
  </section>
);

/**
 * Until an agent has answered for the first time, Home shows what is left before
 * that. The message box comes once nothing is.
 */
function Begin({ who, greeting }: { who: string; greeting: ReactNode }) {
  const setup = useSetup();
  const list = useList(useDraft(NEW) !== "");
  const hasWork = [...useAll("projects").values()].some(
    ({ state }) => state === "open",
  );
  if (setup.state === "asking" || !list.isKnown)
    return <Coming greeting={greeting} />;
  const { isShown, turn } = list;
  // The keyboard is in what waits, and nothing below takes it from there.
  const isAside = turn > 0;
  const isLeft =
    setup.state !== "over" && setup.steps.some(({ state }) => state !== "done");
  return (
    <>
      {isShown && !isLeft && <h1 className="unseen">Home</h1>}
      <Waiting list={list} />
      {isLeft ? (
        <SetupLeft
          setup={setup}
          isAside={isAside}
          who={
            who !== "" && (
              <>
                , <bdi>{who}</bdi>
              </>
            )
          }
        />
      ) : (
        <Start
          wanted={undefined}
          greeting={greeting}
          isBelow={isShown}
          isAside={isAside}
        />
      )}
      {/* Whoever has some begins the next beside the list of it, below. */}
      {isLeft && !hasWork && <WithTool />}
      {setup.state !== "over" && <SetupNote setup={setup} />}
      <Below>
        <NotCounted />
      </Below>
    </>
  );
}

const Below = ({ children }: { children?: ReactNode }) => (
  <div className="home-below">
    <YourWork />
    {children}
  </div>
);

/** `#/home/models` and `#/home/limits` are steps on the way to the first answer. */
function Home({ rest: [step, ...from] }: { rest: readonly string[] }) {
  if (step !== "models" && step !== "limits")
    return (
      <GoOn>
        <StartScreen name="Home" />
      </GoOn>
    );
  const Step = step === "models" ? FirstModels : FirstLimits;
  return (
    <Ready>
      <Step key={from.join("/")} from={from} />
    </Ready>
  );
}

export const home: Screen = {
  id: "home",
  label: "Home",
  icon: <HomeIcon />,
  place: "start",
  Component: Home,
};
