// The rules of tools/registry, which says what a tool may do with each method of
// the engine. tools/registry/schema.md explains every field. Nothing in here
// reads a file or starts anything: scripts/check-tool-registry.ts does that.

export const GROUPS = [
  "find",
  "chat",
  "make",
  "tidy",
  "plan",
  "build",
  "review",
  "settings",
  "go",
] as const;

export const REASONS = [
  "secret",
  "spend_lever",
  "self_escalation",
  "approval_itself",
  "permission_dialog",
  "irreversible_bulk",
  "native_dialog",
] as const;

const PRINCIPALS = ["assistant", "mcp_look", "mcp_change"] as const;

/**
 * The only methods that BACKLOG.toml may have. The list only gets shorter: take
 * a name out when the method gets its entry. It has to be empty before any tool
 * is made from the registry.
 */
export const STILL_OPEN: readonly string[] = [
  "files.read",
  "repository.set_setup",
  "terminal.spawn",
  "workspace.setup_log",
];

/**
 * Methods that only a screen can use and that do nothing for a person by
 * themselves, so there is nothing to offer. An `[[app]]` can only be about one
 * of these, and these can have nothing else. A part of Goober that people use is
 * never added here, however hard it is to make a tool of it.
 */
export const ONLY_THE_APP: readonly string[] = [
  "docs.seen",
  "engine.ping",
  "events.subscribe",
  "events.unsubscribe",
  "files.unwatch",
  "files.watch",
  "pr.unwatch",
  "pr.watch",
  "terminal.attach",
  "terminal.bind_stream",
  "terminal.detach",
  "terminal.resize",
  "work_layout.adopt",
  "work_layout.file_ref",
  "work_layout.touch",
];

/** Methods that only the user calls, whatever an entry says. */
const ONLY_THE_USER: readonly RegExp[] = [
  /^(secrets|limits|links|mcp)\./,
  // Where conversations go, with which key, and to which models.
  /^litellm\.(get|set|set_models|remove)$/,
  // Signing in with ChatGPT, its account and its notice.
  /^chatgpt\.sign_/,
  /^price\.set$/,
  // It spends past what the user allowed. The inbox has a card of its own.
  /^burst\.(continue|answer_now)$/,
  // Whether files of the user are sent to a provider.
  /^project\.set_agent_reading$/,
  // Whether an agent writes plan documents by itself.
  /^agent\.set_plan_documents$/,
  // Whether GitHub is asked about a project, with the user's sign-in.
  /^project\.set_pr_status$/,
  /^repository\.remove$/,
  /^terminal\.input$/,
  /^assistant\.(approve|decline|set_\w+)$/,
  /[._](purge|forget)(_|$)/,
];

/** The most characters of a text on a card, and of one for those who build. */
const CARD_TEXT = 140;
const REMARK = 240;

// Reading the files ------------------------------------------------------------

export type Value = string | number | boolean | Record<string, boolean>;

export interface Table {
  name: string;
  line: number;
  values: Map<string, Value>;
}

/**
 * Reads the small part of TOML that the registry uses: comments, `[[name]]`, and
 * `key = value` with a text in double quotes, a whole number, true, false, or
 * switches in braces. Anything else is a problem and not a guess.
 */
export function readTables(
  text: string,
  problem: (line: number, what: string) => void,
): Table[] {
  const tables: Table[] = [];
  for (const [index, raw] of text.split("\n").entries()) {
    const line = index + 1;
    const said = raw.trim();
    if (said === "" || said.startsWith("#")) continue;
    const head = /^\[\[([a-z]+)\]\]$/.exec(said);
    if (head?.[1]) {
      tables.push({ name: head[1], line, values: new Map() });
      continue;
    }
    const [, key, value] = /^([a-z_]+) = (.+)$/.exec(said) ?? [];
    const read = value === undefined ? undefined : readValue(value);
    const table = tables.at(-1);
    if (key === undefined || read === undefined)
      problem(line, "this is in no form that the registry uses");
    else if (table === undefined) problem(line, `${key} is in no entry`);
    else if (table.values.has(key)) problem(line, `${key} is there twice`);
    else table.values.set(key, read);
  }
  return tables;
}

function readValue(said: string): Value | undefined {
  if (said === "true" || said === "false") return said === "true";
  if (/^\d{1,3}$/.test(said)) return Number(said);
  // Without escapes, because no text here needs one.
  const text = /^"([^"\\]*)"$/.exec(said);
  if (text) return text[1];
  const braces = /^\{ (.+) \}$/.exec(said);
  if (!braces?.[1]) return undefined;
  const switches: Record<string, boolean> = Object.create(null);
  for (const part of braces[1].split(", ")) {
    const [, key, value] = /^([a-z_]+) = (true|false)$/.exec(part) ?? [];
    if (key === undefined || key in switches) return undefined;
    switches[key] = value === "true";
  }
  return switches;
}

// Checking them ----------------------------------------------------------------

export interface Checked {
  problems: string[];
  /** How many methods are in the class 1, 2 and 3. */
  classes: [number, number, number];
  /** How many only the app uses. */
  app: number;
  open: number;
}

interface Entry {
  method: string;
  at: string;
  class: number;
  undo?: string;
}

const FIELDS = new Set([
  "method",
  "class",
  "group",
  "exposure",
  "reads",
  "undo",
  "per_setting",
  "does",
  "does_not",
  "screen",
  "field",
  "reason",
  "withheld",
  "note",
]);

/**
 * Looks at all files of the registry, by name, and at the names of all methods
 * that the engine has.
 */
export function checkRegistry(
  files: ReadonlyMap<string, string>,
  methods: readonly string[],
): Checked {
  const problems: string[] = [];
  const entries: Entry[] = [];
  const app: { method: string; at: string }[] = [];
  const open: { method: string; at: string }[] = [];
  for (const [file, text] of [...files].sort(([a], [b]) => (a < b ? -1 : 1))) {
    const say = (line: number, what: string): void => {
      problems.push(`${file}:${line}: ${what}`);
    };
    checkText(text, say);
    for (const table of readTables(text, say)) {
      const tell = (what: string): void => say(table.line, what);
      const at = `${file}:${table.line}`;
      const expected = file === "BACKLOG.toml" ? ["open"] : ["entry", "app"];
      if (!expected.includes(table.name)) {
        tell(`[[${table.name}]] does not belong here`);
      } else if (table.name === "open") {
        const method = checkWhy(table, tell);
        if (method === undefined) continue;
        open.push({ method, at });
        if (!STILL_OPEN.includes(method))
          tell(`${method} needs an entry: nothing new may be left open`);
      } else if (table.name === "app") {
        const method = checkWhy(table, tell);
        if (method === undefined) continue;
        app.push({ method, at });
        if (!ONLY_THE_APP.includes(method))
          tell(
            `${method} needs an entry: it is not one that only the app uses`,
          );
      } else {
        const entry = checkEntry(table, tell);
        if (entry) entries.push({ ...entry, at });
      }
    }
  }

  const known = new Set(methods);
  const seen = new Map<string, string>();
  for (const { method, at } of [...entries, ...app, ...open]) {
    const before = seen.get(method);
    if (before) problems.push(`${at}: ${method} is at ${before} already`);
    else seen.set(method, at);
    if (!known.has(method))
      problems.push(`${at}: the engine has no method ${method}`);
  }
  for (const method of methods)
    if (!seen.has(method)) problems.push(`${method} has no entry`);

  // An Undo that needs a click of its own, or that a tool can't reach, is none.
  const classOf = new Map(entries.map((it) => [it.method, it.class]));
  for (const { undo, at } of entries)
    if (undo !== undefined && classOf.get(undo) !== 1)
      problems.push(`${at}: undo names ${undo}, which is no method of class 1`);

  const count = (it: number): number =>
    entries.filter((entry) => entry.class === it).length;
  return {
    problems,
    classes: [count(1), count(2), count(3)],
    app: app.length,
    open: open.length,
  };
}

/** What may be in no line of a file, comments included. */
function checkText(
  text: string,
  say: (line: number, what: string) => void,
): void {
  for (const [index, line] of text.split("\n").entries()) {
    if (/[^\x20-\x7e]/.test(line))
      say(
        index + 1,
        "only plain ASCII: no dash, quote or space of another kind",
      );
    if (/(^|[^\w.])(~|\/(Users|home|private|var|tmp|Volumes))\//.test(line))
      say(index + 1, "a path on somebody's Mac");
    if (/\b(sk|pk|fw|ghp|xox[a-z])[-_]\w{6}|[A-Za-z0-9+/=]{32}/.test(line))
      say(index + 1, "something that looks like a key");
  }
}

/** An `[[app]]` or an `[[open]]`: a method and why it is there. */
function checkWhy(
  { values }: Table,
  tell: (what: string) => void,
): string | undefined {
  for (const key of values.keys())
    if (key !== "method" && key !== "why") tell(`${key} is no field of this`);
  checkRemark(values.get("why"), "why", tell);
  return methodOf(values, tell);
}

function checkEntry(
  { values }: Table,
  tell: (what: string) => void,
): Omit<Entry, "at"> | undefined {
  for (const key of values.keys())
    if (!FIELDS.has(key)) tell(`${key} is no field of an entry`);
  const method = methodOf(values, tell);
  const its = values.get("class");
  if (its !== 1 && its !== 2 && its !== 3) {
    tell("class has to be 1, 2 or 3");
    return undefined;
  }
  if (method === undefined) return undefined;
  if (ONLY_THE_APP.includes(method))
    tell(`only the app uses ${method}, so it is an [[app]] and not an entry`);
  if (its !== 3 && ONLY_THE_USER.some((it) => it.test(method)))
    tell(`${method} is for the user only, so its class is 3`);

  const group = values.get("group");
  if (!GROUPS.some((it) => it === group))
    tell(`group has to be one of ${GROUPS.join(", ")}`);
  else if ((its === 3) !== (group === "go"))
    tell("the group go is for class 3, and class 3 for the group go");

  const allowed = (fields: readonly string[]): void => {
    for (const key of ["reads", "undo", "per_setting", "screen", "reason"])
      if (values.has(key) && !fields.includes(key))
        tell(`${key} does not belong to class ${its}`);
  };
  const reads = values.get("reads") === true;
  if (values.has("reads") && !reads) tell("reads is true or left out");
  const undo = values.get("undo");
  if (its === 1) {
    allowed(["reads", "undo", "per_setting"]);
    if (reads === values.has("undo"))
      tell("class 1 either reads or has an undo, and not both");
    if (values.has("undo") && typeof undo !== "string")
      tell("undo is the name of a method");
    if (values.has("per_setting") && !isPerSetting(method, values))
      tell("per_setting is true and only for methods of the settings");
  } else if (its === 2) {
    allowed(["screen"]);
  } else {
    allowed(["screen", "reason"]);
    if (!values.has("screen")) tell("class 3 needs a screen and a field");
    if (!REASONS.some((it) => it === values.get("reason")))
      tell(`reason has to be one of ${REASONS.join(", ")}`);
  }
  checkPlace(values, tell);

  checkCardText(values.get("does"), "does", tell);
  const hasCard = its === 2 || (its === 1 && !reads);
  if (hasCard) checkCardText(values.get("does_not"), "does_not", tell);
  else if (values.has("does_not"))
    tell("does_not is for what a card asks, not for this");

  checkExposure(values, its === 1 && reads, tell);
  if (values.has("note")) checkRemark(values.get("note"), "note", tell);
  return typeof undo === "string"
    ? { method, class: its, undo }
    : { method, class: its };
}

const isPerSetting = (method: string, values: Table["values"]): boolean =>
  method.startsWith("settings.") && values.get("per_setting") === true;

function methodOf(
  values: Table["values"],
  tell: (what: string) => void,
): string | undefined {
  const method = values.get("method");
  if (typeof method === "string" && /^[a-z_]+(\.[a-z_]+)+$/.test(method))
    return method;
  tell("method has to be the name of one, such as project.rename");
  return undefined;
}

function checkPlace(
  values: Table["values"],
  tell: (what: string) => void,
): void {
  const screen = values.get("screen");
  const field = values.get("field");
  if (screen === undefined && field === undefined) return;
  if (typeof screen !== "string" || !/^[a-z]+(\/[a-z-]+)?$/.test(screen))
    tell("screen has to be the address of one, such as settings/limits");
  if (typeof field !== "string" || !/^[a-z]+([._-][a-z]+)*$/.test(field))
    tell("field has to name a place on the screen, such as limits.daily_stop");
}

function checkExposure(
  values: Table["values"],
  isRead: boolean,
  tell: (what: string) => void,
): void {
  const exposure = values.get("exposure");
  if (
    typeof exposure !== "object" ||
    Object.keys(exposure).join() !== PRINCIPALS.join()
  ) {
    tell(`exposure has to say ${PRINCIPALS.join(", ")}, in this order`);
    return;
  }
  const { assistant, mcp_look, mcp_change } = exposure;
  if (mcp_look && !isRead) tell("mcp_look is only for what reads");
  if (mcp_look && !mcp_change) tell("mcp_change can do all that mcp_look can");
  if (mcp_change && !assistant)
    tell("an outside tool gets nothing that the assistant does not get");
  const isWhole = assistant && mcp_change && (mcp_look || !isRead);
  if (!isWhole) checkRemark(values.get("withheld"), "withheld", tell);
  else if (values.has("withheld")) tell("withheld, but nothing is");
}

/** One or two whole sentences that are shown to people. */
function checkCardText(
  text: Value | undefined,
  name: string,
  tell: (what: string) => void,
): void {
  if (typeof text !== "string" || text === "") {
    tell(`${name} needs a text`);
    return;
  }
  checkWords(text, name, CARD_TEXT, tell);
  // Placeholders, code and markup. The engine shows names and amounts itself.
  if (/[^A-Za-z0-9 .,:;'()?-]/.test(text) || /[a-z][._][a-z]/.test(text))
    tell(`${name} has signs that belong to code and not to a card`);
}

function checkRemark(
  text: Value | undefined,
  name: string,
  tell: (what: string) => void,
): void {
  if (typeof text !== "string" || text === "") tell(`${name} needs a text`);
  else checkWords(text, name, REMARK, tell);
}

const BRITISH =
  /\b(\w*(colour|favour|behaviour|honour)\w*|cent(re|red)|licence|dialogue|catalogue|grey|\w+(ise|ised|ising|isation)|cancell(ed|ing)|whilst)\b/i;
/** These end like British words and are none. */
const FINE =
  /\b(otherwise|likewise|wise|promis(e|ed|ing)|rais(e|ed|ing)|precise|exercis(e|ed|ing)|revis(e|ed|ing)|advis(e|ed|ing)|surpris(e|ed|ing)|nois(e|ed)|compris(e|ed|ing)|rise|arise)\b/gi;

/**
 * A coding tool by its name. Whoever uses another one would read about a program
 * that they don't have. The families of models are none, and neither is a folder
 * such as `.codex`.
 */
const CODING_TOOL =
  /\b(Codex|opencode|Claude(?! (Opus|Sonnet|Haiku|Fable)\b)( Code)?)\b/;

function checkWords(
  text: string,
  name: string,
  most: number,
  tell: (what: string) => void,
): void {
  if (text.length > most) tell(`${name} has more than ${most} characters`);
  if (!/^[A-Z]/.test(text) || !/[.?]$/.test(text))
    tell(`${name} has to be whole sentences`);
  if (/ -|- |--/.test(text)) tell(`${name} has a dash`);
  if (/ {2}/.test(text)) tell(`${name} has two spaces in a row`);
  // A Word In Title Case, or WORDS IN CAPITALS.
  if (/\b[A-Z][a-z]+ [A-Z][a-z]+ [A-Z]|\b[A-Z]{2,} [A-Z]{2,}/.test(text))
    tell(`${name} has to be in sentence case`);
  const british = BRITISH.exec(text.replace(FINE, ""));
  if (british)
    tell(`${name} has ${british[0]}, which is not American spelling`);
  const tool = CODING_TOOL.exec(text);
  if (tool)
    tell(`${name} has ${tool[0]}, and it has to be right for any coding tool`);
}
