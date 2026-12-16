import { Menu, type MenuItemConstructorOptions } from "electron";

/**
 * The default menu offers reloading and the developer tools, and links to
 * Electron's website. This one has what the app has.
 */
export function setMenu(development: boolean): void {
  const view: MenuItemConstructorOptions[] = [
    { role: "resetZoom" },
    { role: "zoomIn" },
    { role: "zoomOut" },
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
