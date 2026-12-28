// What a folder can do in an editor, said before the first time that one gets it.
// The engine opens none before there is a yes, and remembers it.

import { Confirm } from "../settings/parts/confirm.tsx";
import { answered, openInEditor, useQuestion } from "./editors.ts";

export function EditorQuestion() {
  const asked = useQuestion();
  if (asked === undefined) return null;
  const { editor, folder, path } = asked;
  const isFolder = path === undefined;
  return (
    <Confirm
      title={
        isFolder
          ? `Open the whole folder in ${editor.name}?`
          : `Open this in ${editor.name}?`
      }
      action={isFolder ? "Open the folder" : "Open it"}
      run={() => openInEditor(editor, folder, path, true)}
      close={answered}
    >
      <p>
        {isFolder
          ? `${editor.name} can run what is set up in there, `
          : `${editor.name} can open the whole project with it and run what is set up in there, `}
        such as tasks, and maybe without asking you. Coding tools write in this
        folder too. So open it only if you trust what is in it.
      </p>
      <p className="soft">
        Goober asks once for each folder, and again after a restart.
      </p>
    </Confirm>
  );
}
