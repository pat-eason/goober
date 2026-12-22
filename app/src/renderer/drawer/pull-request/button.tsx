// How the pull request is, in the top bar, for as long as a session of its project is
// on display. It is there only where the user has turned that on and there is one to
// look for.

import type { ProjectFolder } from "@goober/protocol";
import { useId } from "react";
import { Tip, useTips } from "../../workarea/tooltip.tsx";
import { usePullRequest } from "./data/open.ts";
import { type Glance, glanceOf, useNow } from "./glance.ts";
import { Mark, PullRequestIcon } from "./marks.tsx";
import { PULL_REQUEST } from "./words.ts";

interface Props {
  /** The drawer is open on it. */
  isShown: boolean;
  /** The id of the drawer while it is open. */
  drawer: string | undefined;
  press: () => void;
}

export function PullRequestButton({
  folder,
  ...props
}: Props & { folder: ProjectFolder }) {
  const [known] = usePullRequest(folder.id, false);
  const glance = glanceOf(known, useNow());
  return glance && <Says glance={glance} {...props} />;
}

function Says({
  glance: { mark, word, said, name, isSure },
  isShown,
  drawer,
  press,
}: Props & { glance: Glance }) {
  const id = useId();
  const tips = useTips();
  return (
    <>
      <button
        type="button"
        className="pr-button"
        data-sure={isSure || undefined}
        aria-label={`${PULL_REQUEST}: ${name}`}
        aria-expanded={isShown}
        aria-controls={drawer}
        onClick={press}
        onPointerEnter={(event) => tips.enter(id, event)}
        onPointerMove={({ currentTarget }) => tips.over(id, currentTarget)}
        onPointerLeave={tips.out}
        onPointerDown={() => tips.used(id)}
        onKeyDown={() => tips.used(id)}
        onFocus={({ currentTarget }) => {
          if (currentTarget.matches(":focus-visible"))
            tips.focus(id, currentTarget);
        }}
        onBlur={({ currentTarget }) =>
          tips.blur(currentTarget.matches(":hover"))
        }
      >
        <PullRequestIcon />
        <Mark of={mark} />
        <span className="pr-button-word">{word}</span>
      </button>
      {tips.open && (
        // Whoever listens has heard all of it with the button.
        <Tip
          at={tips.open.element}
          id={`${id}tip`}
          stay={tips.stay}
          out={tips.out}
        >
          {PULL_REQUEST}: {said}
        </Tip>
      )}
    </>
  );
}
