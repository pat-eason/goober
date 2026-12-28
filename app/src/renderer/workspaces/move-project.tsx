import type { Project } from "@goober/protocol";
import { useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { useAll } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { moveToChannel } from "../reading/newcomers.ts";
import {
  Button,
  ButtonLink,
  Choice,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";

/**
 * For a project whose channel lost its name for good. The agents of that channel
 * still join its new sessions, and nobody can change who they are any more, so
 * the project has to leave.
 */
export function MoveProject({ project }: { project: Project }) {
  const channels = useAll("channels");
  const [chosen, setChosen] = useState<string>();
  const { busy, problem, run } = useAction("Not moved.");
  if (channels.get(project.channel_id)?.name !== "purged") return null;
  const others = [...channels.values()].filter(({ archived }) => !archived);
  const to = others.find(({ id }) => id === chosen) ?? others[0];
  return (
    <section className="card" aria-label="Move this project">
      <p className="wide">
        The name of this project's channel was deleted for good. The project
        isn't in the sidebar any more, and who takes part in it can't be changed
        there. Move it to another channel to go on.
      </p>
      {to === undefined ? (
        <ButtonLink href={placeOf.newChannel}>New channel</ButtonLink>
      ) : (
        <>
          <Choice
            label="Channel"
            value={to.id}
            options={others.map(({ id, name }) => [id, plainName(name)])}
            onChoose={setChosen}
          />
          <Button
            busy={busy}
            onClick={() => void run(() => moveToChannel(project, to.id))}
          >
            Move this project
          </Button>
        </>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </section>
  );
}
