// The way to a new piece of work, at the end of the heading over what there is: the
// same button with the same words on Home and on the page of all projects.

import { placeOf } from "../nav/places.ts";
import { ButtonLink, PlusIcon } from "../settings/parts/parts.tsx";

export const NewWork = () => (
  <ButtonLink href={placeOf.newProject()}>
    <PlusIcon />
    New project
  </ButtonLink>
);
