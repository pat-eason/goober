// Where the app opens, and where "New session" leads: a picture and a greeting
// for this time of day, the message box that begins a session, and the sessions
// to go on with.

import { type ReactNode, useState } from "react";
import { useLook } from "../appearance/look.tsx";
import { written } from "../identifiers/names.tsx";
import { usePhase, useProfile } from "../nav/data/workspace.ts";
import { Ready } from "../nav/ready.tsx";
import { Trail } from "../nav/trail.tsx";
import { useSetup } from "../setup/data.ts";
import { SetupLeft, SetupNote } from "../setup/left.tsx";
import { FirstLimits } from "../setup/limits.tsx";
import { HomeIcon } from "../shell/icons.tsx";
import type { Screen } from "../shell/screens.ts";
import { greetingFor, pictureFor } from "./day.ts";
import "./home.css";
import { HomePicture } from "./picture.tsx";
import { RecentSessions } from "./recent.tsx";
import { Start } from "./start.tsx";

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
  const start = <Start wanted={project} greeting={greeting} />;
  return (
    <>
      <Trail parts={[{ name }]} />
      <div className="home">
        {picture && <HomePicture picture={picture} animate={animate} />}
        {usePhase() === "ready" ? (
          name === "Home" ? (
            <Begin who={who} greeting={greeting} start={start} />
          ) : (
            <>
              {start}
              <Below />
            </>
          )
        ) : (
          // The app opens here, also when its engine doesn't.
          <section className="home-card">
            <h1 className="home-greeting">{greeting}</h1>
            <Ready>{null}</Ready>
          </section>
        )}
      </div>
    </>
  );
}

/**
 * Until an agent has answered for the first time, Home shows what is left before
 * that. The message box comes once nothing is.
 */
function Begin({
  who,
  greeting,
  start,
}: {
  who: string;
  greeting: ReactNode;
  start: ReactNode;
}) {
  const setup = useSetup();
  if (setup.state === "asking")
    return (
      <section className="home-card" aria-busy="true">
        <h1 className="home-greeting">{greeting}</h1>
      </section>
    );
  if (setup.state === "over")
    return (
      <>
        {start}
        <Below />
      </>
    );
  const isLeft = setup.steps.some(({ state }) => state !== "done");
  return (
    <>
      {isLeft ? (
        <SetupLeft
          setup={setup}
          who={
            who !== "" && (
              <>
                , <bdi>{who}</bdi>
              </>
            )
          }
        />
      ) : (
        start
      )}
      <SetupNote setup={setup} />
      <Below />
    </>
  );
}

const Below = () => (
  <div className="home-below">
    <RecentSessions />
  </div>
);

/** `#/home/limits` is a step on the way to the first answer. */
function Home({ rest: [step, ...from] }: { rest: readonly string[] }) {
  if (step !== "limits") return <StartScreen name="Home" />;
  return (
    <Ready>
      <FirstLimits key={from.join("/")} from={from} />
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
