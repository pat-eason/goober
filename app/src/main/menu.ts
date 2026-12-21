import { Menu, type MenuItemConstructorOptions } from "electron";

/**
 * The default menu offers reloading and the developer tools, and links to
 * Electron's website. This one has what the app has.
 *
 * The way back to the standard look is here because macOS draws this menu, so
 * it can be read when the window can't. The page listens for the same keys and
 * hears of them first. See appearance/change.ts.
 */
export function setMenu(development: boolean, standardLook: () => void): void {
  const view: MenuItemConstructorOptions[] = [
    { role: "resetZoom" },
    { role: "zoomIn" },
    { role: "zoomOut" },
    { type: "separator" },
    {
      id: "standard-look",
      label: "Back to the standard look",
      accelerator: "Alt+Command+0",
      click: standardLook,
    },
    { type: "separator" },
    { role: "togglefullscreen" },
  ];
  if (development)
    view.push(
      { type: "separator" },
      { role: "reload" },
      { role: "toggleDevTools" },
    );
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      { role: "appMenu" },
      { role: "editMenu" },
      { label: "View", submenu: view },
      { role: "windowMenu" },
    ]),
  );
}
