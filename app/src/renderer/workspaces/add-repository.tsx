import { FolderIcon } from "../nav/icons.tsx";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { addRepository } from "./data.ts";

/**
 * Asks for the folder of a repository in a dialog of the system, and adds it.
 * Nothing in that folder is changed, and no setup is looked for in it.
 */
export function AddRepository({
  label = "Add a repository",
  weight = "second",
  done,
}: {
  label?: string;
  weight?: "main" | "second" | "quiet";
  done: (id: string) => void;
}) {
  const { busy, problem, run } = useAction();
  return (
    <div className="stack">
      <div className="buttons">
        <Button
          weight={weight}
          busy={busy}
          onClick={() =>
            void run(async () => {
              const path = await window.goober.chooseFolder();
              if (path !== null) done(await addRepository(path));
            })
          }
        >
          <FolderIcon />
          {label}
        </Button>
      </div>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
