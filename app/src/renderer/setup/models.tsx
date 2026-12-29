// Where the models come from, for somebody who has chosen nothing yet. What is on
// this Mac already is found and said, and nothing is chosen before a click. One
// click on what is ready is all of it: the next page is the limits.

import { addressFrom, goTo, HOME, placeOf } from "../nav/places.ts";
import { Trail } from "../nav/trail.tsx";
import { PlaceRows } from "../providers/place-rows.tsx";
import { usePlaces } from "../providers/use-places.tsx";
import { ButtonLink, Page, Problem } from "../settings/parts/parts.tsx";
import { ForWork } from "./for-work.tsx";
import { chosenThere, WhereInSteps } from "./go-on.tsx";

/** `from` is where the user wanted to go on. Empty is Home. */
export function FirstModels({ from }: { from: readonly string[] }) {
  const { facts, act, rows, busy, problem } = usePlaces({
    from: [HOME, "models", ...from],
    chosen() {
      // Home knows what is missing next. Whoever came from elsewhere goes back
      // there, by way of the limits: that page leads on when they are chosen.
      chosenThere();
      goTo(from.length === 0 ? placeOf.home : placeOf.firstLimits(from));
    },
  });
  return (
    <>
      <Trail
        parts={[{ name: "Home", href: placeOf.home }, { name: "Models" }]}
      />
      <Page
        title="Where do your agents get their models?"
        lead="You can use more than one, and change this later in Settings."
        before={
          <p className="way-back-line">
            <WhereInSteps />
            {from.length === 0 && <ForWork />}
          </p>
        }
      >
        <PlaceRows facts={facts} act={act} busy={busy} rows={rows} />
        {problem !== undefined && <Problem>{problem}</Problem>}
        <div className="buttons">
          <ButtonLink weight="quiet" href={addressFrom(from)}>
            Not now
          </ButtonLink>
        </div>
      </Page>
    </>
  );
}
