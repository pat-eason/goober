// What the languages look like: the words that mean something in each, and what
// texts and comments are in. Whatever is only true for one of them is a function
// beside it.
//
// The name of a language comes from a file or from what an agent wrote. It is only
// ever looked up in the list at the end.

import { isSpace, type Kind, type Scan } from "./scan.ts";

/** A text or a comment, from how it begins to how it ends. */
export interface Quote {
  open: string;
  /** Undefined for whatever ends with its line. */
  close?: string;
  kind: Kind;
  /** A backslash takes the next character with it. */
  escapes?: boolean;
  /** It can go over several lines. */
  lines?: boolean;
  /** Code within it begins with this, and ends with "}". */
  hole?: string;
  nests?: boolean;
  /** What has to be before it. */
  after?: "space" | "no word";
}

export interface Language {
  /** By the first character of how they begin, the longest first. */
  quotes: ReadonlyMap<string, readonly Quote[]>;
  keywords: ReadonlySet<string>;
  /** Only when something comes after them: they are names as well. */
  softly: ReadonlySet<string>;
  constants: ReadonlySet<string>;
  types: ReadonlySet<string>;
  /** What can be in a word besides letters, digits and "_". */
  letters: string;
  isCaseless: boolean;
  /** Types begin with a capital letter, and in some what is called as well. */
  capitals: boolean | "or called";
  /** A word before "(" is called. */
  calls: boolean;
  /** `class: "x"` is a key, whatever the word means elsewhere. */
  hasKeys: boolean;
  hasTags?: "in code" | "only" | undefined;
  /** Before a line, and after it. */
  begin?: ((it: Scan) => void) | undefined;
  end?: ((it: Scan) => void) | undefined;
  /** What only this language has. True when it has gone on. */
  own?: ((it: Scan, char: string) => boolean) | undefined;
  /** What a text is that ends at `at`, when it is no text. */
  nameOf?: ((it: Scan, at: number) => Kind | undefined) | undefined;
}

type Written = Partial<
  Omit<Language, "quotes" | "keywords" | "softly" | "constants" | "types">
> & {
  quotes?: readonly Quote[];
  keywords?: string;
  softly?: string;
  constants?: string;
  types?: string;
};

const words = (all = ""): ReadonlySet<string> =>
  new Set(all.split(" ").filter((each) => each !== ""));

function language(it: Written): Language {
  const quotes = new Map<string, Quote[]>();
  for (const quote of it.quotes ?? []) {
    const first = quote.open[0] as string;
    quotes.set(first, [...(quotes.get(first) ?? []), quote]);
  }
  for (const all of quotes.values())
    all.sort((a, b) => b.open.length - a.open.length);
  return {
    letters: "",
    isCaseless: false,
    capitals: false,
    calls: false,
    hasKeys: false,
    ...it,
    quotes,
    keywords: words(it.keywords),
    softly: words(it.softly),
    constants: words(it.constants),
    types: words(it.types),
  };
}

const text = (mark: string, more: Partial<Quote> = {}): Quote => ({
  open: mark,
  close: mark,
  kind: "string",
  escapes: true,
  ...more,
});
const rest = (open: string, more: Partial<Quote> = {}): Quote => ({
  open,
  kind: "comment",
  ...more,
});
export const BLOCK: Quote = {
  open: "/*",
  close: "*/",
  kind: "comment",
  lines: true,
};
const APART = { after: "no word" } as const;
const HASH = rest("#", { after: "space" });

/** Where the next one is that is not a space. */
function next(it: Scan, from: number): string | undefined {
  let at = from;
  while (isSpace(it.text[at])) {
    it.step();
    at++;
  }
  return it.text[at];
}

/** Whether nothing is before it in its line, except spaces and `marks`. */
const isFirst = (it: Scan, marks = ""): boolean =>
  it.last === "" || marks.includes(it.last);

/** `@Injectable` and `@cached`. */
function decorator(it: Scan, char: string): boolean {
  if (char !== "@" || !it.isWord(it.text[it.at + 1])) return false;
  it.take(it.endOfWord(it.at + 1, "."), "call");
  return true;
}

// JavaScript and TypeScript -----------------------------------------------------

/** Which program runs the file. */
function program(it: Scan): boolean {
  if (it.at > 0 || !it.text.startsWith("#!")) return false;
  it.take(it.text.length, "comment");
  return true;
}

/** `/[a-z]+/i`, where a value can be. */
function pattern(it: Scan, char: string): boolean {
  const { text, at } = it;
  const after = text[at + 1];
  if (char !== "/" || !it.wantsValue || it.gaveUp) return false;
  if (after === undefined || "/*".includes(after)) return false;
  let isInClass = false;
  for (let end = at + 1; end < text.length; end++) {
    it.step();
    const char = text[end];
    if (char === "\\") end++;
    else if (char === "[") isInClass = true;
    else if (char === "]") isInClass = false;
    else if (char === "/" && !isInClass) {
      it.take(it.endOfWord(end + 1), "string");
      it.wantsValue = false;
      return true;
    }
  }
  it.gaveUp = true;
  return false;
}

/** `<Row>` where a value can be. `a < b` and `<T,>(it: T)` are none. */
function element(it: Scan, char: string): boolean {
  if (char !== "<") return false;
  const { text, at } = it;
  const isEnd = text[at + 1] === "/";
  if (!it.wantsValue && !isEnd) return false;
  const from = at + (isEnd ? 2 : 1);
  const end = it.endOfWord(from, ".:-");
  if (end === from && text[end] !== ">") return false;
  const after = text[end];
  if (after !== undefined && !isSpace(after) && !"/>".includes(after))
    return false;
  if (text.startsWith(" extends ", end)) return false;
  it.enterTag();
  return true;
}

const SCRIPT = {
  quotes: [
    rest("//"),
    BLOCK,
    text('"', APART),
    text("'", APART),
    text("`", { lines: true, hole: "${" }),
  ],
  keywords:
    "async await break case catch class const continue debugger default delete do else export extends finally for function if import in instanceof let new return static super switch this throw try typeof var void while with yield",
  softly: "as from get of set",
  constants: "false Infinity NaN null true undefined",
  letters: "$",
  capitals: true,
  calls: true,
  hasKeys: true,
} satisfies Written;

const TYPED = {
  ...SCRIPT,
  keywords: `${SCRIPT.keywords} enum implements interface private protected public readonly satisfies`,
  softly: `${SCRIPT.softly} abstract asserts declare infer is keyof module namespace override type unique`,
  types: "any bigint boolean never number object string symbol unknown",
} satisfies Written;

const javascript = language({
  ...SCRIPT,
  hasTags: "in code",
  own: (it, char) =>
    pattern(it, char) ||
    element(it, char) ||
    decorator(it, char) ||
    program(it),
});
const typescript = language({
  ...TYPED,
  own: (it, char) => pattern(it, char) || decorator(it, char) || program(it),
});
const typescriptWithTags = language({
  ...TYPED,
  hasTags: "in code",
  own: (it, char) =>
    pattern(it, char) ||
    element(it, char) ||
    decorator(it, char) ||
    program(it),
});

const json = language({
  quotes: [rest("//"), BLOCK, text('"')],
  constants: "true false null",
  nameOf: (it, at) => (next(it, at) === ":" ? "tag" : undefined),
});

// Others with braces ------------------------------------------------------------

const rust = language({
  quotes: [
    rest("//"),
    { ...BLOCK, nests: true },
    text('"', { lines: true }),
    { ...text('b"', APART), close: '"' },
    ...["", "#", "##", "###"].map((marks) => ({
      ...text(`r${marks}"`, { escapes: false, lines: true }),
      close: `"${marks}`,
    })),
  ],
  keywords:
    "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self static struct super trait type union unsafe use where while",
  constants: "false true",
  types:
    "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize Self",
  capitals: true,
  calls: true,
  own(it, char) {
    const { text, at } = it;
    if (char === "'") {
      // One character, or the name of a lifetime.
      const end = text[at + 1] === "\\" ? text.indexOf("'", at + 3) : at + 2;
      if (end > at && end < at + 12 && text[end] === "'")
        it.take(end + 1, "string");
      else it.take(it.endOfWord(at + 1), "type");
      return true;
    }
    if (!it.isWord(char) || it.last === ".") return false;
    if (char >= "0" && char <= "9") return false;
    const end = it.endOfWord(at);
    if (text[end] !== "!" || !"([{ ".includes(text[end + 1] ?? "=")) {
      // It is an ordinary word, or a text that begins like one.
      return false;
    }
    it.take(end + 1, "call");
    return true;
  },
});

const go = language({
  quotes: [
    rest("//"),
    BLOCK,
    text('"'),
    text("'"),
    text("`", { escapes: false, lines: true }),
  ],
  keywords:
    "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
  constants: "false iota nil true",
  types:
    "any bool byte comparable complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr",
  capitals: "or called",
  calls: true,
});

const java = language({
  quotes: [
    rest("//"),
    BLOCK,
    text('"'),
    text("'"),
    text('"""', { lines: true }),
  ],
  keywords:
    "abstract assert break case catch class const continue default do else enum extends final finally for goto if implements import instanceof interface native new package private protected public return static strictfp super switch synchronized this throw throws transient try var volatile while",
  softly: "permits record sealed yield",
  constants: "false null true",
  types: "boolean byte char double float int long short void",
  capitals: true,
  calls: true,
  own: decorator,
});

const c = language({
  quotes: [rest("//"), BLOCK, text('"'), text("'")],
  keywords:
    "alignas alignof asm auto break case catch class const consteval constexpr constinit const_cast continue decltype default delete do dynamic_cast else enum explicit export extern final for friend goto if inline mutable namespace new noexcept operator override private protected public register reinterpret_cast restrict return sizeof static static_assert static_cast struct switch template this thread_local throw try typedef typeid typename union using virtual volatile while",
  constants: "false NULL nullptr true",
  types:
    "bool char double float int long short signed size_t ssize_t unsigned void wchar_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t uintptr_t",
  capitals: true,
  calls: true,
  own(it, char) {
    const { text, at } = it;
    if (char === "#" && isFirst(it)) {
      it.take(it.endOfWord(at + 1), "keyword");
      return true;
    }
    // Behind #include. A comparison never comes right after a keyword.
    if (char !== "<" || !it.spans.at(-1) || it.spans.length > 1) return false;
    if (text.slice(it.spans[0]?.start, it.spans[0]?.end) !== "#include")
      return false;
    const end = text.indexOf(">", at);
    if (end < 0) return false;
    it.take(end + 1, "string");
    return true;
  },
});

// Python and Ruby ---------------------------------------------------------------

const PYTHON_TEXTS = [
  text('"'),
  text("'"),
  text('"""', { lines: true }),
  text("'''", { lines: true }),
];
const python = language({
  quotes: [rest("#"), ...PYTHON_TEXTS],
  keywords:
    "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield",
  softly: "case match type",
  constants: "False None True Ellipsis",
  types:
    "bool bytes complex dict float frozenset int list object set str tuple self cls",
  capitals: true,
  calls: true,
  own(it, char) {
    if (decorator(it, char)) return true;
    // The letters before a text belong to it, as in rb"\d".
    if (!"rRbBfFuUtT".includes(char)) return false;
    const { text, at } = it;
    const from = "\"'".includes(text[at + 1] ?? " ")
      ? at + 1
      : /^[rRbBfFtT]$/.test(text[at + 1] ?? "") &&
          "\"'".includes(text[at + 2] ?? " ")
        ? at + 2
        : undefined;
    if (from === undefined) return false;
    const quote = it.language.quotes
      .get(text[from] as string)
      ?.find(({ open }) => text.startsWith(open, from));
    if (!quote) return false;
    it.at = from;
    it.enter(quote, at);
    return true;
  },
});

const ruby = language({
  quotes: [
    HASH,
    text('"', { hole: "#{" }),
    text("'", APART),
    text("`", { hole: "#{" }),
  ],
  keywords:
    "alias and begin break case class def defined? do else elsif end ensure extend for if in include module next not or private protected public raise redo require require_relative rescue retry return self super then undef unless until when while yield attr_accessor attr_reader attr_writer",
  constants: "false nil true",
  letters: "?!",
  capitals: true,
  calls: true,
  hasKeys: true,
  own(it, char) {
    const { text, at } = it;
    const isSymbol =
      char === ":" && text[at + 1] !== ":" && text[at - 1] !== ":";
    if (!isSymbol && char !== "@" && char !== "$") return false;
    let from = at + 1;
    if (char === "@" && text[from] === "@") from++;
    const end = it.endOfWord(from);
    if (end === from) return false;
    it.take(end, isSymbol ? "number" : "type");
    return true;
  },
});

// For a shell --------------------------------------------------------------------

/** After these comes a command again. */
const THEN = words("! do elif else if then time until while");
const ENDS = " \t\r|&;()<>\"'`$";

function shellWord(it: Scan): boolean {
  const { text, at } = it;
  let end = at;
  for (; end < text.length && !ENDS.includes(text[end] as string); end++) {
    it.step();
    if (text[end] === "\\") end++;
    // A variable of its own, and the command comes after it.
    if (it.isCommand && text[end] === "=") {
      it.take(end, "type");
      let value = end + 1;
      while (value < text.length && !ENDS.includes(text[value] as string)) {
        it.step();
        value++;
      }
      it.take(value, undefined);
      return true;
    }
  }
  end = Math.min(end, text.length);
  if (end === at) return false;
  const word = text.slice(at, end);
  const { keywords } = it.language;
  if (it.isCommand && keywords.has(word)) {
    it.take(end, "keyword");
    it.isCommand = THEN.has(word);
  } else if (word === "in" && text.trimStart().startsWith("for ")) {
    it.take(end, "keyword");
  } else {
    it.take(end, it.isCommand ? "call" : undefined);
    it.isCommand = false;
  }
  return true;
}

const HEREDOC = /^<<-?[ ]?(?:"(\w{1,40})"|'(\w{1,40})'|(\w{1,40}))/;

const shell = language({
  quotes: [
    HASH,
    text('"', { lines: true }),
    text("'", { escapes: false, lines: true, ...APART }),
  ],
  keywords:
    "! break case continue do done elif else esac exit export fi for function if local readonly return select set shift source then time trap unset until while",
  begin(it) {
    if (it.open?.what === "command") {
      it.open = undefined;
      it.isCommand = false;
    } else if (/^\s{0,8}[$%] /.test(it.text)) {
      // As it is shown in a manual.
      it.take(it.text.search(/[$%]/) + 1, "comment");
    }
  },
  end(it) {
    if (it.open !== undefined) return;
    if (it.after) it.open = it.after;
    else if (it.text.endsWith("\\")) it.open = { what: "command" };
  },
  own(it, char) {
    const { text, at } = it;
    const after = text[at + 1];
    switch (char) {
      case "$": {
        if (after === "(") {
          it.take(at + 2, undefined);
          it.isCommand = true;
        } else if (after === "{") {
          const end = text.indexOf("}", at);
          it.take(end < 0 ? text.length : end + 1, "type");
        } else {
          const end = it.endOfWord(at + 1);
          it.take(end > at + 1 ? end : Math.min(at + 2, text.length), "type");
        }
        return true;
      }
      case "<": {
        const [mark, ...names] = HEREDOC.exec(text.slice(at, at + 48)) ?? [];
        const line = names.find((each) => each !== undefined);
        if (mark === undefined || line === undefined) break;
        it.take(at + mark.length, "string");
        it.after = { what: "until", line };
        return true;
      }
      case ">":
      case "&":
        // As in 2>&1 and &>, which begin no command.
        if (after !== (char === ">" ? "&" : ">")) break;
        it.take(it.endOfWord(at + 2), undefined);
        return true;
    }
    if (ENDS.includes(char)) {
      if ("|&;(`".includes(char)) it.isCommand = true;
      if ("\"'".includes(char)) return false;
      it.take(at + 1, undefined);
      return true;
    }
    if ("#{}".includes(char)) {
      if (char === "#") return false;
      it.take(at + 1, undefined);
      return true;
    }
    return shellWord(it);
  },
});

// Settings and data ---------------------------------------------------------------

const YAML_NUMBER = /^[-+]?[0-9][0-9_.]{0,40}$/;

const yaml = language({
  quotes: [HASH, text('"'), text("'", { escapes: false })],
  constants: "false no null off on true yes ~",
  nameOf: (it, at) => (it.text[at] === ":" ? "tag" : undefined),
  begin(it) {
    if (it.open?.what !== "deeper") return;
    const { text, open } = it;
    let than = 0;
    while (text[than] === " ") than++;
    if (than > open.than || than === text.length) it.at = text.length;
    else it.open = undefined;
  },
  own(it, char) {
    const { text, at, language } = it;
    if ("\"'".includes(char) || (char === "#" && isSpace(text[at - 1] ?? " ")))
      return false;
    if ("[]{},".includes(char)) {
      it.take(at + 1, undefined);
      return true;
    }
    if (char === "-" && isFirst(it, "-") && isSpace(text[at + 1] ?? " ")) {
      it.take(at + 1, undefined);
      return true;
    }
    if ("&*!".includes(char)) {
      let end = at + 1;
      while (end < text.length && !isSpace(text[end])) {
        it.step();
        end++;
      }
      it.take(end, "type");
      return true;
    }
    if ("|>".includes(char) && isFirst(it, ":-")) {
      const name = it.spans.find(({ kind }) => kind === "tag");
      it.after = { what: "deeper", than: name?.start ?? text.search(/\S/) };
      it.take(text.length, undefined);
      return true;
    }
    let end = at;
    let isName = false;
    for (; end < text.length; end++) {
      it.step();
      const each = text[end] as string;
      isName = each === ":" && isSpace(text[end + 1] ?? " ");
      if (isName || "[]{},".includes(each)) break;
      if (each === " " && text[end + 1] === "#") break;
    }
    while (end > at + 1 && isSpace(text[end - 1])) end--;
    const word = text.slice(at, end);
    const isKnown = language.constants.has(word.toLowerCase());
    if (isName) it.take(end, "tag");
    else
      it.take(
        Math.max(end, at + 1),
        isKnown || YAML_NUMBER.test(word) ? "number" : undefined,
      );
    if (isName) it.take(end + 1, undefined);
    return true;
  },
  end(it) {
    if (it.after) it.open = it.after;
  },
});

const toml = language({
  quotes: [
    rest("#"),
    text('"'),
    text("'", { escapes: false }),
    text('"""', { lines: true }),
    text("'''", { escapes: false, lines: true }),
  ],
  constants: "false inf nan true",
  letters: "-.",
  nameOf: (it, at) => (next(it, at) === "=" ? "tag" : undefined),
  own(it, char) {
    const { text, at } = it;
    if (char === "[" && isFirst(it)) {
      const end = text.lastIndexOf("]");
      if (end < 0) return false;
      it.take(end + 1, "type");
      return true;
    }
    if (!it.isWord(char)) return false;
    const end = it.endOfWord(at);
    const isName = next(it, end) === "=";
    // Also a date.
    if (!isName && !/[0-9]/.test(char)) return false;
    it.take(end, isName ? "tag" : "number");
    return true;
  },
});

const sql = language({
  quotes: [
    rest("--"),
    BLOCK,
    text("'", { escapes: false, lines: true }),
    text('"', { escapes: false }),
    text("`", { escapes: false }),
  ],
  isCaseless: true,
  keywords:
    "add all alter analyze and any as asc begin between by cascade case check collate column commit concurrently conflict constraint create cross current_date current_time current_timestamp database default deferrable delete desc distinct do drop each else end escape except exclude exists explain extension fetch filter for foreign from full function generated grant group having if ilike in index inner insert intersect interval into is isolation join key language lateral left level like limit locked materialized natural not nothing notnull nowait nulls of offset on only or order outer over partition policy primary procedure recursive references refresh rename replace restrict returning returns revoke right rollback row rows savepoint schema select sequence set share similar skip some start table temp temporary then to transaction trigger truncate union unique update using vacuum values view when where window with without",
  constants: "false null true",
  types:
    "bigint bigserial blob boolean bytea char character date datetime decimal double float inet int integer json jsonb numeric precision real serial smallint text time timestamp timestamptz tinyint uuid varchar",
  calls: true,
});

const css = language({
  quotes: [BLOCK, rest("//", { after: "space" }), text('"'), text("'")],
  letters: "-",
  calls: true,
  own(it, char) {
    const { text, at } = it;
    if ("{};".includes(char)) {
      it.isValue = false;
      it.take(at + 1, undefined);
      return true;
    }
    if ("@!".includes(char)) {
      it.take(it.endOfWord(at + 1), "keyword");
      return true;
    }
    if ("#.".includes(char) && it.isWord(text[at + 1])) {
      if (char === "." && /[0-9]/.test(text[at + 1] as string)) return false;
      it.take(it.endOfWord(at + 1), it.isValue ? "number" : "type");
      return true;
    }
    if (!it.isWord(char) || /[0-9]/.test(char)) return false;
    // "-1px" is a number with its sign.
    if (char === "-" && /[0-9.]/.test(text[at + 1] ?? "")) return false;
    const end = it.endOfWord(at);
    const isName =
      !it.isValue &&
      isFirst(it, "{};") &&
      text[end] === ":" &&
      isSpace(text[end + 1] ?? " ");
    if (isName) it.isValue = true;
    if (!isName && !text.startsWith("--", at)) return false;
    it.take(end, isName ? "tag" : "type");
    return true;
  },
});

const html = language({
  quotes: [
    { open: "<!--", close: "-->", kind: "comment", lines: true },
    text('"', { escapes: false, lines: true }),
    text("'", { escapes: false, lines: true }),
  ],
  letters: "-",
  hasTags: "only",
  begin(it) {
    it.open ??= { what: "children", under: undefined };
  },
});

const LINES: readonly (readonly [string, Kind])[] = [
  ["+", "added"],
  ["-", "removed"],
  ["@@", "type"],
  ["diff ", "comment"],
  ["index ", "comment"],
];
/** What a program says has changed. The code in it can be in any language. */
const diff = language({
  begin(it) {
    const [, kind] = LINES.find(([mark]) => it.text.startsWith(mark)) ?? [];
    it.take(it.text.length, kind, 0);
  },
});

// Which one it is ---------------------------------------------------------------

const NAMES: readonly (readonly [Language, string])[] = [
  [javascript, "js jsx mjs cjs javascript node"],
  [typescript, "ts mts cts typescript"],
  [typescriptWithTags, "tsx"],
  [json, "json jsonc json5 jsonl"],
  [rust, "rs rust"],
  [python, "py pyi python python3"],
  [go, "go golang"],
  [shell, "sh bash zsh shell console shell-session shellsession"],
  [yaml, "yml yaml"],
  [toml, "toml"],
  [sql, "sql pgsql postgres postgresql mysql sqlite"],
  [css, "css scss less"],
  [html, "html htm xml svg vue"],
  [java, "java"],
  [c, "c h cc cpp cxx hh hpp c++"],
  [ruby, "rb ruby rake gemspec"],
  [diff, "diff patch"],
];

const BY_NAME: ReadonlyMap<string, Language> = new Map(
  NAMES.flatMap(([language, names]) =>
    names.split(" ").map((name) => [name, language] as const),
  ),
);

/** By what is behind the fence of a block, such as `ts title="pay.ts"`. */
export const languageOf = (fence: string): Language | undefined =>
  BY_NAME.get((/^[\w+-]{1,40}/.exec(fence)?.[0] ?? "").toLowerCase());

/** By how the name of a file ends. */
export const languageOfFile = (path: string): Language | undefined =>
  BY_NAME.get((/\.(\w{1,12})$/.exec(path)?.[1] ?? "").toLowerCase());
