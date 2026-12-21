// Collects the licences of everything that goes into a Goober.app. Fails when
// something has none, so a new dependency can't slip in without one.
//
// Usage: node scripts/licenses.ts PACKAGES DIR
//   PACKAGES  what bundle.ts wrote down: the JavaScript packages in the build
//   DIR       gets the files

import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, "..");
const [packages, dir] = process.argv.slice(2);
if (packages === undefined || dir === undefined)
  throw new Error("usage: licenses.ts PACKAGES DIR");

/** The programs in the bundle. */
const PROGRAMS = ["goober-engine", "goober-hook"];

/** Published without the text of their licence, which is MIT. */
const WITHOUT_TEXT = "https://github.com/madsmtm/objc2";

const MIT = `This package comes without the text of its licence. It says that it can be used
under the MIT licence, whose text is:

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN
AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;

interface Part {
  name: string;
  version: string;
  license: string | null;
  from: string | null;
  texts: string[];
}

function textsIn(folder: string): string[] {
  return readdirSync(folder)
    .filter((name) =>
      /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(name),
    )
    .sort()
    .flatMap((name) => {
      const path = join(folder, name);
      // Some have a folder with one file for each licence.
      const files = readdirOrNothing(path)?.map((each) => join(path, each));
      return (files ?? [path]).map((file) => readFileSync(file, "utf8").trim());
    });
}

function readdirOrNothing(path: string): string[] | undefined {
  try {
    return readdirSync(path).sort();
  } catch {
    return undefined;
  }
}

interface Metadata {
  packages: {
    id: string;
    name: string;
    version: string;
    license: string | null;
    repository: string | null;
    source: string | null;
    manifest_path: string;
  }[];
  resolve: {
    nodes: {
      id: string;
      deps: { pkg: string; dep_kinds: { kind: string | null }[] }[];
    }[];
  };
}

/** What is linked into the programs, not what builds or tests them. */
function crates(): Part[] {
  const args = ["metadata", "--format-version=1", "--locked"];
  const here = ["--filter-platform", "aarch64-apple-darwin"];
  const options = {
    cwd: root,
    maxBuffer: 1024 ** 3,
    encoding: "utf8",
  } as const;
  const metadata: Metadata = JSON.parse(
    execFileSync("cargo", [...args, ...here], options),
  );
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const waiting = metadata.packages
    .filter(({ name, source }) => source === null && PROGRAMS.includes(name))
    .map(({ id }) => id);
  if (waiting.length !== PROGRAMS.length) throw new Error("a program is gone");
  const linked = new Set(waiting);
  for (let id = waiting.pop(); id !== undefined; id = waiting.pop())
    for (const { pkg, dep_kinds } of nodes.get(id)?.deps ?? []) {
      if (linked.has(pkg) || !dep_kinds.some(({ kind }) => kind === null))
        continue;
      linked.add(pkg);
      waiting.push(pkg);
    }
  return metadata.packages
    .filter(({ id, source }) => linked.has(id) && source !== null)
    .map(({ name, version, license, repository, manifest_path }) => {
      const texts = textsIn(dirname(manifest_path));
      const isKnown = repository === WITHOUT_TEXT && license?.includes("MIT");
      if (texts.length === 0 && isKnown) texts.push(MIT);
      return { name, version, license, from: repository, texts };
    });
}

const scripts = (): Part[] =>
  (JSON.parse(readFileSync(packages, "utf8")) as string[]).map((folder) => {
    const manifest = JSON.parse(
      readFileSync(join(folder, "package.json"), "utf8"),
    );
    const { name, version, license = null, repository } = manifest;
    const from = repository?.url ?? repository ?? null;
    return { name, version, license, from, texts: textsIn(folder) };
  });

/** They are in the app as files, and their licence has to go with every copy. */
const FONTS = join(root, "app/assets/fonts");
const fonts = (): Part[] =>
  JSON.parse(readFileSync(join(FONTS, "FONTS.json"), "utf8")).map(
    (font: Record<string, string>) => ({
      name: font.family,
      version: font.version,
      license: font.licence,
      from: font.source,
      texts: [readFileSync(join(FONTS, font.licence_file as string), "utf8")],
    }),
  );

const parts = [...crates(), ...scripts(), ...fonts()].sort((a, b) =>
  `${a.name} ${a.version}`.localeCompare(`${b.name} ${b.version}`, "en"),
);
const without = parts.filter(({ texts }) => texts.length === 0);
if (without.length > 0)
  throw new Error(
    `no licence text: ${without.map(({ name, version, license }) => `${name} ${version} (${license})`).join(", ")}`,
  );

const LINE = "=".repeat(79);
const entry = ({ name, version, license, from, texts }: Part): string =>
  [
    LINE,
    `${name} ${version}`,
    `Licence: ${license ?? "see below"}`,
    ...(from === null ? [] : [`From: ${from}`]),
    LINE,
    "",
    texts.join(`\n\n${"-".repeat(79)}\n\n`),
    "",
  ].join("\n");

mkdirSync(dir, { recursive: true });
writeFileSync(
  join(dir, "THIRD-PARTY.txt"),
  `Goober is made with these ${parts.length} packages and fonts. Where a package can be used under one of\nseveral licences, all of them are here.\n\n${parts.map(entry).join("\n")}`,
);
const take = (from: string, to: string): void => {
  if (!existsSync(from)) throw new Error(`there is no ${from}`);
  cpSync(from, join(dir, to));
};
take(join(root, "LICENSE"), "LICENSE.txt");
take(join(root, "NOTICE"), "NOTICE.txt");
const electron = join(root, "app/node_modules/electron/dist");
take(join(electron, "LICENSE"), "ELECTRON.txt");
take(join(electron, "LICENSES.chromium.html"), "CHROMIUM.html");
// The library of the language is in every program. What its notices are said to
// be comes with the compiler.
const compiler = execFileSync("rustc", ["--print", "sysroot"], {
  cwd: root,
  encoding: "utf8",
}).trim();
take(
  join(compiler, "share/doc/rust/COPYRIGHT-library.html"),
  "RUST-LIBRARY.html",
);
console.log(`licenses: ${parts.length} packages and fonts`);
