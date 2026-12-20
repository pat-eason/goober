// What scripts/check-bundle.sh looks for in a packaged app. Everything is read
// from the bundle, because what was asked for and what came out can differ.

import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { FUSES, readArchive, readFuses } from "./lib/bundle.ts";

const app = process.argv[2] ?? "";
const problems: string[] = [];
const must = (is: boolean, what: string): void => {
  if (!is) problems.push(what);
};
/** What a program prints, also when it doesn't like what it is given. */
const run = (program: string, ...args: string[]): string => {
  const { stdout, stderr } = spawnSync(program, args, {
    encoding: "utf8",
    maxBuffer: 1024 ** 3,
  });
  return `${stdout}${stderr}`;
};

const contents = join(app, "Contents");
const info = JSON.parse(
  execFileSync("/usr/bin/plutil", [
    "-convert",
    "json",
    "-o",
    "-",
    join(contents, "Info.plist"),
  ]).toString(),
);
const id: string = info.CFBundleIdentifier;
const isTest = id === "app.goober.desktop.test";
must(isTest || id === "app.goober.desktop", `the id is ${id}`);

// What it is -------------------------------------------------------------------

const main = join(contents, "MacOS", info.CFBundleExecutable);
const programs = ["goober-engine", "goober-hook"].map((name) =>
  join(contents, "Resources/bin", name),
);
for (const program of [main, ...programs])
  must(
    existsSync(program) &&
      run("/usr/bin/file", "-b", program).trim() ===
        "Mach-O 64-bit executable arm64",
    `${program} is no program for Apple silicon`,
  );
const verified = spawnSync("/usr/bin/codesign", [
  "--verify",
  "--deep",
  "--strict",
  app,
]);
must(verified.status === 0, "the signature doesn't fit");
const entitled = (path: string) =>
  run("/usr/bin/codesign", "-d", "--entitlements", "-", "--xml", path);
for (const program of programs)
  must(!entitled(program).includes("<key>"), `${program} has an entitlement`);
// This one would let another program read its memory.
must(
  !entitled(main).includes("get-task-allow"),
  "the app can be opened with a debugger",
);

// The fuses ----------------------------------------------------------------------

const WANTED: Record<(typeof FUSES)[number], boolean> = {
  runAsNode: false,
  enableCookieEncryption: false,
  enableNodeOptionsEnvironmentVariable: false,
  enableNodeCliInspectArguments: false,
  enableEmbeddedAsarIntegrityValidation: true,
  onlyLoadAppFromAsar: true,
  loadBrowserProcessSpecificV8Snapshot: false,
  grantFileProtocolExtraPrivileges: false,
};
const fuses = readFuses(app);
for (const name of FUSES)
  must(
    fuses[name] === WANTED[name],
    `the fuse ${name} is ${fuses[name]} and not ${WANTED[name]}`,
  );
// A newer Electron can have more. Somebody has to decide about them.
for (const name of Object.keys(fuses))
  must(name in WANTED || name === "number 9", `there is a new fuse, ${name}`);

// The app's own code --------------------------------------------------------------

const { hash, files } = readArchive(app);
const integrity = info.ElectronAsarIntegrity ?? {};
must(
  integrity["Resources/app.asar"]?.hash === hash,
  "app.asar isn't the one that the app will accept",
);
const resources = readdirSync(join(contents, "Resources"));
must(
  resources.every(
    (name) =>
      ["app.asar", "bin", "licenses", "electron.icns"].includes(name) ||
      name.endsWith(".lproj"),
  ),
  `there is more in Resources: ${resources.join(", ")}`,
);
const code = files.get("main.cjs")?.toString() ?? "";
const preload = files.get("preload.cjs")?.toString() ?? "";
must(code !== "" && preload !== "", "there is no app in app.asar");
for (const path of files.keys())
  must(!/\.(map|tsx?)$|(^|\/)\.env/.test(path), `${path} is in app.asar`);
for (const [path, bytes] of files)
  must(!bytes.includes("sourceMappingURL="), `${path} names a source map`);
/** Only a build for working on Goober takes these from the environment. */
for (const name of [
  "GOOBER_DATA_DIR",
  "GOOBER_ENGINE_BIN",
  "GOOBER_WINDOW",
  "GOOBER_TEST_ANSWER",
])
  must(code.includes(name) === isTest, `${name} in main.cjs, or not`);

// The engine ----------------------------------------------------------------------

const [engine = ""] = programs;
const symbols = run("/usr/bin/nm", engine);
const texts = run("/usr/bin/strings", "-a", engine);
const isScripted =
  /FakeProvider/.test(symbols) && /fake\.(script|more)/.test(texts);
// What a release build may have is known in one place.
const features = run(
  join(import.meta.dirname, "check-release-features.sh"),
  join(import.meta.dirname, ".."),
  engine,
);
// It only says where it would work, for a user who doesn't exist. Nothing is
// opened or made.
const { stdout: place } = spawnSync(engine, ["--print-data-dir"], {
  env: { HOME: "/made-up" },
  encoding: "utf8",
});
must(place.startsWith("/made-up/Library/"), "the engine doesn't start");
// Without these the lines above would see nothing.
must(/ChatProvider/.test(symbols), "the engine has no names to look at");
if (isTest) must(isScripted, "the engine has no scripted providers");
else must(features.includes("check-release-features: ok"), features);
// The Keychain and the Trash of whoever runs it belong to the release only.
must(
  /_SecItemCopyMatching/.test(symbols) !== isTest,
  "the Keychain is in the engine of the tests, or not in the real one",
);
must(
  features.includes("does not use the user's Trash") === isTest,
  "the Trash is in the engine of the tests, or not in the real one",
);

// Everything ----------------------------------------------------------------------

const all = readdirSync(app, { recursive: true, withFileTypes: true });
for (const entry of all) {
  const path = join(entry.parentPath, entry.name);
  must(
    !/^\.env|^token$|LaunchAgents|LaunchDaemons|\.(pem|p12|key)$/i.test(
      entry.name,
    ),
    `${path} doesn't belong there`,
  );
  if (!entry.isFile()) continue;
  const bytes = readFileSync(path);
  // It says who built it, and what their folders are called.
  must(!bytes.includes(homedir()), `${path} has the path of a home folder`);
}
must(
  ["SMAppService", "launchctl"].every((word) => !code.includes(word)),
  "the app starts something at login",
);

// The licences --------------------------------------------------------------------

const licences = join(contents, "Resources/licenses");
for (const name of [
  "LICENSE.txt",
  "NOTICE.txt",
  "THIRD-PARTY.txt",
  "ELECTRON.txt",
  "CHROMIUM.html",
  "RUST-LIBRARY.html",
])
  must(existsSync(join(licences, name)), `the licence ${name} is missing`);
const third = readFileSync(join(licences, "THIRD-PARTY.txt"), "utf8");
for (const name of ["react", "zustand", "@xterm/xterm", "rusqlite", "tokio"])
  must(third.includes(`\n${name} `), `${name} has no licence in the bundle`);
const fonts = [...files.keys()].filter((path) => path.endsWith(".woff2"));
must(fonts.length > 0, "there are no fonts");
for (const font of fonts)
  must(
    files.has(font.replace(/[^/]+$/, "OFL.txt")),
    `${font} has no licence beside it`,
  );

for (const problem of problems) console.error(`check-bundle: ${problem}`);
if (problems.length > 0) process.exit(1);
console.log(
  `check-bundle: ok, ${isTest ? "the one for tests" : "the one for people"}`,
);
