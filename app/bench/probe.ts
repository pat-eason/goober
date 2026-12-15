// Shows one notification and writes down what the app was told about it.
// Run by scripts/probe-notification.sh, from a packaged and signed build.

import { writeFileSync } from "node:fs";
import { app, BrowserWindow, Notification } from "electron";

/** Time to answer the permission prompt, find the notification and click it. */
const TIMEOUT_MS = 120_000;
const REPEAT_MS = 15_000;

export function runNotificationProbe(out: string): void {
  const seen = { shown: false, clicked: false, error: "" };
  const finish = () => {
    writeFileSync(out, JSON.stringify(seen));
    app.exit(0);
  };

  const window = new BrowserWindow({
    width: 460,
    height: 180,
    title: "Goober notification probe",
    webPreferences: { contextIsolation: true, sandbox: true },
  });
  window.loadURL(
    `data:text/html;charset=utf-8,${encodeURIComponent(
      "<body style='font: 15px system-ui; padding: 12px'>If macOS asks, " +
        "choose <b>Allow</b>. Then click the notification named " +
        "<b>Goober probe</b>.<br><br>Closing this window means no " +
        "notification appeared.</body>",
    )}`,
  );
  window.on("closed", finish);

  // The first one can be lost while the permission prompt is open, so repeat.
  const shown: Notification[] = []; // Unreferenced ones would stop reporting.
  const show = () => {
    const notification = new Notification({
      title: "Goober probe",
      body: "Click this notification.",
    });
    notification.on("show", () => {
      seen.shown = true;
    });
    notification.on("click", () => {
      seen.clicked = true;
      finish();
    });
    notification.on("failed", (_event, error) => {
      seen.error = error;
    });
    notification.show();
    shown.push(notification);
  };
  show();
  setInterval(show, REPEAT_MS);
  setTimeout(finish, TIMEOUT_MS);
}
