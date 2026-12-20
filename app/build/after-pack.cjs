// Takes out of the bundle what Electron brings along and Goober doesn't have.
// electron-builder runs this before it sets the fuses and signs.

const { execFileSync } = require("node:child_process");
const { rmSync } = require("node:fs");
const { join } = require("node:path");

exports.default = async ({ appOutDir, packager }) => {
  const app = join(appOutDir, `${packager.appInfo.productFilename}.app`);
  const plist = join(app, "Contents/Info.plist");
  // What Electron shows when there is no app.
  rmSync(join(app, "Contents/Resources/default_app.asar"));
  for (const key of [
    "ElectronAsarIntegrity.Resources/default_app\\.asar",
    // It allows connections without encryption. The app makes none at all.
    "NSAppTransportSecurity",
  ])
    execFileSync("/usr/bin/plutil", ["-remove", key, plist]);
};
