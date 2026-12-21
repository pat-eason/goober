// What scripts/check-fonts.sh looks at. It gets the root of the repository and,
// on standard input, the font files that a commit could contain, one on a line.

import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = process.argv[2] ?? "";
const FOLDER = "app/assets/fonts";
const NOTICES = "THIRD_PARTY_NOTICES.md";

interface Family {
  id: string;
  use: string;
  family: string;
  version: string;
  source: string;
  licence: string;
  licence_file: string;
  copyright: string;
  /** Said by the licence: a changed file may not have this name. */
  reserved_name?: string;
  files: { file: string; original: string; weight: string; sha256: string }[];
}

/** Apple lets nobody pass these on. The app uses them by name. */
const OF_THE_MAC =
  /menlo|monaco|new ?york|san ?francisco|sf[ -]?(pro|mono|compact|ns)|system-ui/i;

const problems: string[] = [];
const read = (path: string): string | undefined =>
  existsSync(join(root, path))
    ? readFileSync(join(root, path), "utf8")
    : undefined;

const TEXTS = [
  "id",
  "use",
  "family",
  "version",
  "source",
  "licence",
  "licence_file",
  "copyright",
] as const;

/** The part of the notices that begins with this heading. */
function section(notices: string, heading: string): string | undefined {
  const lines = notices.split("\n");
  const start = lines.indexOf(`### ${heading}`);
  if (start < 0) return undefined;
  const end = lines.findIndex(
    (line, at) => at > start && /^#{1,3} /.test(line),
  );
  return lines.slice(start, end < 0 ? undefined : end).join("\n");
}

function check(font: Family, notices: string): void {
  const say = (problem: string) =>
    problems.push(`${font.family ?? font.id ?? "?"}: ${problem}`);
  const missing = TEXTS.filter(
    (field) => typeof font[field] !== "string" || font[field] === "",
  );
  if (missing.length > 0) return void say(`no ${missing.join(", ")}`);
  if (!["interface", "code"].includes(font.use))
    say("use is interface or code");
  if (OF_THE_MAC.test(font.family)) say("a font of macOS can't be passed on");

  if (font.licence !== "OFL-1.1") say("its licence is not OFL-1.1");
  const licence = read(join(FOLDER, font.licence_file));
  if (licence === undefined) say(`there is no ${font.licence_file}`);
  else {
    if (!/SIL OPEN FONT LICENSE Version 1\.1/.test(licence))
      say(`${font.licence_file} is not the text of the licence`);
    if (!licence.includes(font.copyright))
      say(`${font.licence_file} has another copyright line`);
  }
  const reserved = /with Reserved Font Names? /i.test(font.copyright);
  if (reserved !== (font.reserved_name !== undefined))
    say("reserved_name and the copyright line don't agree");

  if (!Array.isArray(font.files) || font.files.length === 0)
    return void say("it has no files");
  for (const { file, original, weight, sha256 } of font.files) {
    if (!original || !weight) say(`${file}: no original or weight`);
    if (join(dirname(file), "OFL.txt") !== font.licence_file)
      say(`${file}: its licence is not beside it, as OFL.txt`);
    const path = join(root, FOLDER, file);
    if (!existsSync(path)) {
      say(`there is no ${file}`);
      continue;
    }
    const bytes = readFileSync(path);
    if (bytes.subarray(0, 4).toString("latin1") !== "wOF2")
      say(`${file} is not WOFF2`);
    if (createHash("sha256").update(bytes).digest("hex") !== sha256)
      say(`${file} is not the file that was taken: its SHA-256 is another one`);
  }

  const heading = `${font.family} ${font.version}`;
  const notice = section(notices, heading);
  if (notice === undefined) return void say(`${NOTICES} has no "${heading}"`);
  const says = [
    font.copyright,
    font.source,
    `${FOLDER}/${font.licence_file}`,
    ...(font.reserved_name === undefined ? [] : [font.reserved_name]),
  ];
  for (const text of says)
    if (!notice.includes(text)) say(`${NOTICES} does not say ${text}`);
}

const there = readFileSync(0, "utf8").split("\n").filter(Boolean);
const list = read(join(FOLDER, "FONTS.json"));
const fonts: Family[] = list === undefined ? [] : JSON.parse(list);
const notices = read(NOTICES) ?? "";
for (const font of fonts) check(font, notices);

const ids = fonts.map(({ id }) => id);
for (const id of ids.filter((id, at) => ids.indexOf(id) !== at))
  problems.push(`${id}: listed twice`);

// Nothing beside the list: no file that nobody has a licence for.
const listed = new Set(
  fonts.flatMap(({ licence_file, files = [] }) => [
    licence_file,
    ...files.map(({ file }) => file),
  ]),
);
for (const path of there)
  if (
    !path.startsWith(`${FOLDER}/`) ||
    !listed.has(path.slice(FOLDER.length + 1))
  )
    problems.push(`${path}: a font that FONTS.json does not have`);
if (existsSync(join(root, FOLDER)))
  for (const entry of readdirSync(join(root, FOLDER), {
    recursive: true,
    withFileTypes: true,
  })) {
    if (!entry.isFile() || entry.name === ".DS_Store") continue;
    const path = join(entry.parentPath, entry.name).slice(
      join(root, FOLDER).length + 1,
    );
    if (path !== "FONTS.json" && !listed.has(path))
      problems.push(`${FOLDER}/${path}: not in FONTS.json`);
  }

if (problems.length > 0) {
  console.log([...new Set(problems)].join("\n"));
  process.exitCode = 1;
} else console.log(`${fonts.length} families`);
