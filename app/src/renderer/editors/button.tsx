import { Button } from "../settings/parts/parts.tsx";
import { Icon } from "../shell/icons.tsx";
import { openInEditor, useEditor } from "./editors.ts";

/**
 * Opens a file of a folder, or the folder itself without a `path`. It isn't there
 * on a Mac without any of the editors that Goober knows.
 */
export function EditorButton({
  folder,
  path,
}: {
  folder: string;
  path?: string;
}) {
  const editor = useEditor();
  if (editor === undefined) return null;
  const what = path === undefined ? "Open the folder in" : "Open in";
  const label = `${what} ${editor.name}`;
  return (
    <Button
      weight="quiet"
      aria-label={label}
      title={label}
      onClick={() => void openInEditor(editor, folder, path)}
    >
      <Icon>
        <path d="M8 3.500H3.500v9h9V8M9.500 2.500h4v4M13 3 7.500 8.500" />
      </Icon>
    </Button>
  );
}
