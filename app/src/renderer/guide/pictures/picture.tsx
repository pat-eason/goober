// A picture with its button and its one line of text. The picture is drawn by the
// app and looks like the app, and it is nothing but a picture: nothing in it can be
// pressed, focused or read out. What it says is in the line, for everybody.

import {
  type ComponentType,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { Button } from "../../settings/parts/parts.tsx";
import { Icon } from "../../shell/icons.tsx";
import { Play, type Shown, type Step, secondsOf } from "./play.ts";
import "./pictures.css";

export interface Drawing {
  /** All of it in one sentence. */
  says: string;
  steps: readonly [Step, ...Step[]];
  /** `at` is the step that it is at. Without one, all of it is there and lit. */
  Draw: ComponentType<{ at: number | undefined }>;
}

const PlayIcon = () => (
  <Icon>
    <path d="M5.500 3.500v9L12.500 8z" />
  </Icon>
);

const StopIcon = () => (
  <Icon>
    <path d="M4.500 4.500h7v7h-7z" />
  </Icon>
);

const NextIcon = () => (
  <Icon>
    <path d="M4 3.500v9L10 8zM12.500 3.500v9" />
  </Icon>
);

export function Picture({
  of: { says, steps, Draw },
  playsByItself = false,
}: {
  of: Drawing;
  /** Once, as soon as all of it is in view: its last step is at its end. */
  playsByItself?: boolean;
}) {
  const [play] = useState(() => new Play(steps));
  const shown = useSyncExternalStore(play.watch, play.shown);
  const isStill = useLessMotion();
  /** Nobody asked for it, so a screen reader goes on with what it was reading. */
  const [isUnasked, setIsUnasked] = useState(false);
  const whole = useRef<HTMLDivElement>(null);
  const { at, isMoving } = shown;

  // Whoever wants less motion wants it now.
  useEffect(() => {
    if (isStill && isMoving) play.stop();
  }, [play, isStill, isMoving]);

  // Nobody sees a window that is behind another one.
  useEffect(() => {
    if (!isMoving) return;
    const look = () => {
      if (document.hidden) play.stop();
    };
    document.addEventListener("visibilitychange", look);
    return () => document.removeEventListener("visibilitychange", look);
  }, [play, isMoving]);

  const isDue = useRef(playsByItself);
  useEffect(() => {
    if (!isDue.current || isStill || whole.current === null) return;
    const observer = new IntersectionObserver(
      (entries) => {
        const isInView = entries.at(-1)?.isIntersecting ?? false;
        if (!isDue.current || !isInView || document.hidden) return;
        isDue.current = false;
        observer.disconnect();
        setIsUnasked(true);
        play.start(true);
      },
      { threshold: 0.99 },
    );
    observer.observe(whole.current);
    return () => observer.disconnect();
  }, [play, isStill]);

  const press = () => {
    isDue.current = false;
    setIsUnasked(false);
    if (isMoving) play.stop();
    else if (at === undefined) play.start(!isStill);
    else play.next();
  };

  return (
    // No figure: its name would be its caption, and all of that would be read twice.
    <div className="picture" data-at={at ?? "still"} ref={whole}>
      <div className="picture-stage" inert aria-hidden="true">
        <Draw at={at} />
      </div>
      <div className="picture-caption">
        <Button onClick={press}>
          <Labels shown={shown} steps={steps} isStill={isStill} />
        </Button>
        <Stops count={steps.length} at={at} />
        <div className="picture-line">
          <span role="status" aria-live={isUnasked ? "off" : "polite"}>
            {at === undefined ? says : steps[at]?.says}
          </span>
          {/* The longest one makes the room, so that nothing moves for another. */}
          {[says, ...steps.map((step) => step.says)].map((line) => (
            <span key={line} aria-hidden="true">
              {line}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

/** All that the button can say, one above the other, and one of them is seen. */
function Labels({
  shown: { at, isMoving, wasSeen },
  steps,
  isStill,
}: {
  shown: Shown;
  steps: readonly Step[];
  isStill: boolean;
}) {
  const length = `${secondsOf(steps)} seconds`;
  const isByHand = at === undefined ? isStill : !isMoving;
  const isLast = at === steps.length - 1;
  const labels = isByHand
    ? {
        "Show the steps": at === undefined && PlayIcon,
        "Next step": at !== undefined && !isLast && NextIcon,
        "Show all of it": isLast && StopIcon,
      }
    : {
        [`Play, ${length}`]: at === undefined && !wasSeen && PlayIcon,
        [`Play again, ${length}`]: at === undefined && wasSeen && PlayIcon,
        Stop: at !== undefined && StopIcon,
      };
  return (
    <span className="picture-labels">
      {Object.entries(labels).map(([label, Sign]) => (
        <span key={label} data-is={Sign ? "seen" : undefined}>
          {Sign ? <Sign /> : <PlayIcon />}
          {label}
        </span>
      ))}
    </span>
  );
}

/** How far it is, on a track with a stop for each step. */
const Stops = ({ count, at }: { count: number; at: number | undefined }) => (
  <span className="picture-stops" aria-hidden="true">
    {Array.from({ length: count }, (_, stop) => (
      <span
        // biome-ignore lint/suspicious/noArrayIndexKey: a step is its place.
        key={stop}
        data-is={at !== undefined && stop <= at ? "reached" : undefined}
      />
    ))}
  </span>
);

// The Mac's own setting ----------------------------------------------------------------

const WISH = "(prefers-reduced-motion: reduce)";

function watchWish(changed: () => void): () => void {
  const wish = matchMedia(WISH);
  wish.addEventListener("change", changed);
  return () => wish.removeEventListener("change", changed);
}

const useLessMotion = (): boolean =>
  useSyncExternalStore(watchWish, () => matchMedia(WISH).matches);
