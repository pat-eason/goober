// Changing the setup of a repository that Goober has already. It is saved by a
// button and not by leaving the field, as other texts are: it is what will run,
// so the user decides when it is finished.

import type { TextPurge } from "@goober/protocol";
import { useEffect, useState } from "react";
import { explain, explainBlock, fieldOf } from "../nav/data/problems.ts";
import { announce, keepFocus } from "../settings/parts/messages.ts";
import { Button, Problem } from "../settings/parts/parts.tsx";
import { loadRepository, saveSetup, useRepository } from "./data.ts";
import {
  CommandField,
  FilesField,
  filesIn,
  type SetupText,
  sameSetup,
  setupText,
} from "./setup-fields.tsx";

/** The setup of a repository, which lists leave out, once it is here. */
export function useSetup(id: string | undefined) {
  const repository = useRepository(id);
  const missing = repository !== undefined && repository.setup === undefined;
  useEffect(() => {
    if (id !== undefined && missing) loadRepository(id);
  }, [id, missing]);
  return repository?.setup;
}

export function SetupEditor({
  id,
  saved,
}: {
  id: string;
  /** For a place that has nothing more to show once it is. */
  saved?: () => void;
}) {
  const setup = useSetup(id);
  const [typed, setTyped] = useState<SetupText>();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<{ error: unknown }>();
  const [old, setOld] = useState<TextPurge>();
  if (setup === undefined)
    return <p className="note">Asking the engine for the setup.</p>;

  const stored = setupText(setup);
  const now = typed ?? stored;
  const changed = !sameSetup(now, stored);
  const type = (change: Partial<SetupText> | undefined) => {
    setTyped(change && { ...now, ...change });
    setFailed(undefined);
    setOld(undefined);
  };
  const save = async () => {
    setBusy(true);
    setFailed(undefined);
    try {
      const files = filesIn(now.files);
      setOld(await saveSetup(id, { command: now.command, files }));
      // Unless the user has gone on typing.
      setTyped((latest) => (latest === typed ? undefined : latest));
      announce("The setup is saved.");
      if (saved) {
        saved();
        keepFocus();
      }
    } catch (error) {
      setFailed({ error });
    }
    setBusy(false);
  };
  const field = fieldOf(failed?.error);
  const about = (name: string) =>
    failed && field === name ? explain(failed.error) : undefined;
  return (
    <div className="stack">
      <CommandField
        value={now.command}
        onText={(command) => type({ command })}
        problem={about("setup_command")}
      />
      <FilesField
        repository={id}
        value={now.files}
        onText={(files) => type({ files })}
        problem={about("copy_files")}
      />
      {failed && field !== "setup_command" && field !== "copy_files" && (
        <Problem>{explain(failed.error)}</Problem>
      )}
      <div className="buttons">
        <Button busy={busy} onClick={() => void save()}>
          Save setup
        </Button>
        {changed && (
          <Button
            weight="quiet"
            onClick={() => {
              type(undefined);
              keepFocus();
            }}
          >
            Undo changes
          </Button>
        )}
        {changed ? (
          <span className="note">Not saved yet.</span>
        ) : (
          old && (
            <span className="note">
              Saved.
              {!old.finished &&
                ` The old text isn't deleted everywhere yet, because ${explainBlock(old.blocked_by)}. Goober keeps trying.`}
            </span>
          )
        )}
      </div>
    </div>
  );
}
