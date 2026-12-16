import { BrowserWindow, dialog, type WebContents } from "electron";

/**
 * Let the user choose a folder for a project, in a dialog of the system on top
 * of their window. Null when they close it. The path is the one thing that a
 * page learns about the disk, and only about the folder that was chosen.
 */
export async function chooseFolder(
  contents: WebContents,
): Promise<string | null> {
  const window = BrowserWindow.fromWebContents(contents);
  if (window === null) return null;
  const { canceled, filePaths } = await dialog.showOpenDialog(window, {
    message: "Choose the folder of the project",
    buttonLabel: "Use this folder",
    properties: ["openDirectory", "createDirectory"],
  });
  const [path, ...more] = filePaths;
  return canceled || path === undefined || more.length > 0 ? null : path;
}
