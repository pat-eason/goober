//! What looks like a key in the text of a file.
//!
//! A private key hides its whole file, because nothing around it is worth more
//! than what a mistake would cost. Everything else that looks like a key is only
//! taken out itself, so these shapes can be broad: whoever reads the rest of the
//! file loses nothing by it.
//!
//! This is a help and no promise. It does not find a password in code or in a
//! sentence, a key in several pieces, a short password, or anything encoded.

use crate::secrets::{is_environment, of_example, without_copy};

/// Stands where a key was. It has no line break in it, so the lines of a file
/// keep their numbers.
pub const MASK: &str = "<left out: looks like a key>";

/// The text without its keys, and how many were taken out. None when it holds a
/// private key. `path` says what kind of file it is.
pub(crate) fn without_keys(path: &str, text: String) -> Option<(String, usize)> {
    if has_private_key(&text) {
        return None;
    }
    let mut found = by_its_looks(&text);
    if is_settings(path) {
        named(&text, &mut found);
    }
    if found.is_empty() {
        return Some((text, 0));
    }
    Some(masked(&text, found))
}

/// Whether a text that is in no file is a key, or has one in it.
pub(crate) fn looks_like_key(text: &str) -> bool {
    has_private_key(text) || !by_its_looks(text).is_empty()
}

/// What a file itself has to have, so that this can be in what is left of it
/// without its keys. A part of the text can come from a [`MASK`]: `key: <` is
/// there wherever a key comes after `key: `. Empty when all of it can.
pub(crate) fn beside_masks(text: &str) -> &str {
    let (all, mask) = (text.as_bytes(), MASK.as_bytes());
    let mut beside = None;
    // Each place where the two can lie over each other, from the one where the
    // last letter of the mask is the first of the text.
    for place in 0..all.len() + mask.len() - 1 {
        let from = place.saturating_sub(mask.len() - 1);
        let skipped = (mask.len() - 1).saturating_sub(place);
        let both = (all.len() - from).min(mask.len() - skipped);
        if all[from..from + both] != mask[skipped..skipped + both] {
            continue;
        }
        if beside.is_some() {
            // There can be more than one mask in it.
            return "";
        }
        let (before, after) = (&text[..from], &text[from + both..]);
        beside = Some(if before.len() > after.len() {
            before
        } else {
            after
        });
    }
    beside.unwrap_or(text)
}

/// The keys that nobody has to give a name to.
fn by_its_looks(text: &str) -> Vec<Span> {
    let mut found = Vec::new();
    for shape in SHAPES {
        shape.find(text, &mut found);
    }
    in_addresses(text, &mut found);
    found
}

/// Where one is, from its first byte to the one after its last.
type Span = (usize, usize);

fn masked(text: &str, mut found: Vec<Span>) -> (String, usize) {
    found.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut count) = (0, 0);
    for (from, to) in found {
        // Two shapes can fit the same key.
        if from >= copied {
            out.push_str(&text[copied..from]);
            out.push_str(MASK);
            count += 1;
        }
        copied = copied.max(to);
    }
    out.push_str(&text[copied..]);
    (out, count)
}

/// Letters and digits.
fn plain(it: u8) -> bool {
    it.is_ascii_alphanumeric()
}

/// The same with what stands between the parts of a name.
fn word(it: u8) -> bool {
    plain(it) || it == b'_'
}

fn dashed(it: u8) -> bool {
    word(it) || it == b'-'
}

fn base64(it: u8) -> bool {
    plain(it) || matches!(it, b'+' | b'/' | b'=')
}

fn base32(it: u8) -> bool {
    it.is_ascii_uppercase() || matches!(it, b'2'..=b'7')
}

/// How a key goes on after its start.
enum Part {
    Is(&'static str),
    /// As many of these as there are, and at least this many.
    Run(fn(u8) -> bool, usize),
    /// This many, with the end of a word after them.
    Just(fn(u8) -> bool, usize),
}

/// What the keys of one service look like.
struct Shape {
    starts: &'static [&'static str],
    then: &'static [Part],
}

use Part::{Is, Just, Run};

const fn shape(starts: &'static [&'static str], then: &'static [Part]) -> Shape {
    Shape { starts, then }
}

const SHAPES: &[Shape] = &[
    // AWS.
    shape(&["AKIA", "ASIA"], &[Just(base32, 16)]),
    // GitHub and GitLab.
    shape(&["ghp_", "gho_", "ghu_", "ghs_", "ghr_"], &[Run(plain, 36)]),
    shape(&["github_pat_"], &[Run(word, 60)]),
    shape(&["glpat-"], &[Run(dashed, 20)]),
    // Those who run models. The first is of several of them.
    shape(&["sk-"], &[Run(dashed, 20)]),
    shape(&["fw_"], &[Run(plain, 20)]),
    shape(&["hf_"], &[Run(plain, 30)]),
    // Slack, Stripe and Linear.
    shape(
        &["xoxa-", "xoxb-", "xoxe-", "xoxp-", "xoxr-", "xoxs-"],
        &[Run(dashed, 10)],
    ),
    shape(&["xapp-"], &[Run(dashed, 22)]),
    shape(
        &["hooks.slack.com/services/T"],
        &[Run(word, 1), Is("/B"), Run(word, 1), Is("/"), Run(word, 20)],
    ),
    shape(&["sk_live_", "rk_live_"], &[Run(plain, 16)]),
    shape(&["whsec_"], &[Run(base64, 24)]),
    shape(&["lin_api_", "lin_oauth_"], &[Run(plain, 32)]),
    // Google, npm, PyPI and SendGrid.
    shape(&["AIza"], &[Run(dashed, 35)]),
    shape(&["ya29."], &[Run(dashed, 20)]),
    shape(&["GOCSPX-"], &[Run(dashed, 20)]),
    shape(&["npm_"], &[Run(plain, 36)]),
    shape(&["pypi-"], &[Run(dashed, 50)]),
    shape(&["SG."], &[Run(dashed, 16), Is("."), Run(dashed, 16)]),
    // A signed token, whoever made it.
    shape(
        &["eyJ"],
        &[
            Run(dashed, 10),
            Is(".eyJ"),
            Run(dashed, 10),
            Is("."),
            Run(dashed, 20),
        ],
    ),
];

impl Shape {
    fn find(&self, text: &str, found: &mut Vec<Span>) {
        for start in self.starts {
            for (from, _) in text.match_indices(start) {
                if !begins(text, from) {
                    continue;
                }
                let end = ends(text.as_bytes(), from + start.len(), self.then);
                found.extend(end.map(|to| (from, to)));
            }
        }
    }
}

/// Where the parts of a key end that begin here.
fn ends(text: &[u8], mut at: usize, parts: &[Part]) -> Option<usize> {
    let count = |at: usize, of: fn(u8) -> bool| text[at..].iter().take_while(|it| of(**it)).count();
    for part in parts {
        at += match part {
            Is(part) => text[at..]
                .starts_with(part.as_bytes())
                .then_some(part.len())?,
            Run(of, least) => Some(count(at, *of)).filter(|it| it >= least)?,
            Just(of, many) => {
                let is_whole = count(at, *of) >= *many;
                let ends = text.get(at + many).is_none_or(|it| !word(*it));
                (is_whole && ends).then_some(*many)?
            }
        };
    }
    Some(at)
}

/// Whether a word can begin here. `disk-…` has no `sk-` in it. A line break that
/// is written as `\n` ends with a letter and is none.
fn begins(text: &str, at: usize) -> bool {
    let before = &text.as_bytes()[..at];
    match before {
        [.., b'\\', b'n' | b'r' | b't'] | [] => true,
        // `%3D` and the like, in an address.
        [.., b'%', a, b] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit() => true,
        [.., last] => !word(*last),
    }
}

const BEGIN: &str = "-----BEGIN ";

/// Base64 that makes it a key and not a text about one.
const KEY_AT_LEAST: usize = 40;

/// Whether there is a private key, and not only its first line.
fn has_private_key(text: &str) -> bool {
    text.match_indices(BEGIN).any(|(at, _)| {
        let rest = &text[at + BEGIN.len()..];
        let Some(end) = rest.find("-----").filter(|end| *end <= 80) else {
            return false;
        };
        let kind = rest[..end].strip_suffix(" BLOCK").unwrap_or(&rest[..end]);
        let is_private = kind == "PRIVATE KEY" || kind.ends_with(" PRIVATE KEY");
        is_private && is_key(&rest[end + 5..])
    })
}

/// Whether the lines after the first one are a key. They can be in a string, and
/// each in one of its own.
fn is_key(mut rest: &str) -> bool {
    let mut length = 0;
    loop {
        let from = rest.len();
        rest = after_break(rest);
        let line = rest.bytes().take_while(|it| base64(*it)).count();
        length += line;
        if length >= KEY_AT_LEAST {
            return true;
        }
        rest = match rest[line..].strip_prefix(": ") {
            // A line that says more about the key: `Proc-Type`, `Version`.
            Some(more) if length == line => {
                length = 0;
                &more[end_of_line(more)..]
            }
            _ => &rest[line..],
        };
        // `Proc-Type` has a dash in it.
        if length == line && rest.starts_with('-') && !rest.starts_with("--") {
            let end = end_of_line(rest);
            if rest[..end].contains(": ") {
                length = 0;
                rest = &rest[end..];
            }
        }
        if rest.len() == from {
            return false;
        }
    }
}

/// Up to the next line break, real or written as `\n` or `&#10;`.
fn end_of_line(text: &str) -> usize {
    let mut entities = text.match_indices("&#").map(|it| it.0);
    let ends = [
        text.find('\n'),
        text.find("\\n"),
        text.find('\r'),
        entities.find(|at| after_entity(&text[*at..]).is_some()),
    ];
    ends.into_iter().flatten().min().unwrap_or(text.len())
}

/// Leave out line breaks and what can stand around a line in a file: blanks,
/// quotes, and the signs that put strings together or begin a comment. Those of
/// a patch too, that adds the line or takes it away.
fn after_break(from: &str) -> &str {
    let around = |it: char| it.is_whitespace() || "\"'`,|>#*".contains(it);
    let mut text = from;
    loop {
        let before = text.len();
        text = text.trim_start_matches(around);
        text = after_escape(text)
            .or_else(|| after_entity(text))
            .unwrap_or(text);
        for written in ["\\\n", "+ ", "+\n", "//", ". "] {
            text = text.strip_prefix(written).unwrap_or(text);
        }
        // Not in the middle of a line, and not the dashes around the last one.
        if text.len() < from.len()
            && let Some(rest) = text.strip_prefix('-')
            && !rest.starts_with('-')
        {
            text = rest;
        }
        if text.len() == before {
            return text;
        }
    }
}

/// What follows a line break or a tab that is written as `\n`. In a string that
/// is in another string it has two backslashes, and so on.
fn after_escape(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('\\')?.trim_start_matches('\\');
    rest.strip_prefix(['n', 'r', 't'])
}

/// And for one that is written as in a page: `&#10;`, or `&#xA;`.
fn after_entity(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("&#")?;
    let end = rest.bytes().take(8).position(|it| it == b';')?;
    let number = &rest[..end];
    let number = match number.strip_prefix(['x', 'X']) {
        Some(number) => u32::from_str_radix(number, 16),
        None => number.parse(),
    };
    matches!(number, Ok(9 | 10 | 13)).then(|| &rest[end + 1..])
}

/// A password in an address: `scheme://name:password@host`.
fn in_addresses(text: &str, found: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices("://") {
        if !at.checked_sub(1).is_some_and(|it| plain(bytes[it])) {
            continue;
        }
        let start = at + 3;
        let ends = |it: &u8| it.is_ascii_whitespace() || b"/\"'`\\<>".contains(it);
        let end = bytes[start..].iter().position(ends);
        let end = end.map_or(bytes.len(), |it| start + it);
        // A password can have an `@` in it, and a host cannot.
        let Some(host) = bytes[start..end].iter().rposition(|it| *it == b'@') else {
            continue;
        };
        let host = start + host;
        let Some(colon) = bytes[start..host].iter().position(|it| *it == b':') else {
            continue;
        };
        let from = start + colon + 1;
        let is_filled_in_later = bytes[from..host].iter().any(|it| b"${".contains(it));
        if host - from >= 6 && !is_filled_in_later {
            found.push((from, host));
        }
    }
}

/// Files that hold settings, by their endings. In code, a name like `password`
/// mostly stands before something that is none.
const SETTINGS: [&str; 18] = [
    "vars",
    "tfvars",
    "json",
    "jsonc",
    "json5",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "properties",
    "xml",
    "txt",
    "plist",
    "sh",
    "bash",
    "zsh",
];

fn is_settings(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let name = name.to_lowercase();
    let name = without_copy(&name);
    // An example of settings has the ending of an example.
    let of = of_example(name).unwrap_or(name);
    // The dot at the start of a name is not that of an ending.
    match of.get(1..).and_then(|it| it.rsplit_once('.')) {
        Some((_, ending)) => SETTINGS.contains(&ending) || is_environment(name),
        None => true,
    }
}

/// What such a name says about its value, without what stands between its parts.
const NAMED: [&str; 8] = [
    "secret",
    "password",
    "passwd",
    "passphrase",
    "apikey",
    "accesskey",
    "privatekey",
    "encryptionkey",
];

/// The longest name that is looked at, in bytes.
const NAME: usize = 100;

/// The shortest value that is taken for a key.
const VALUE: usize = 16;

/// The values of settings that are called a secret: `password = "…"`.
fn named(text: &str, found: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    let mut after = 0;
    for (at, _) in text.match_indices([':', '=', '>']) {
        if at < after || !is_secret(bytes, at) {
            continue;
        }
        let blank = |it: &u8| !matches!(it, b' ' | b'\t' | b'=' | b'>' | b':');
        let Some(start) = bytes[at..].iter().position(blank).map(|it| at + it) else {
            return;
        };
        // In a string, a quote has a backslash before it.
        let start = start + usize::from(bytes[start] == b'\\');
        let quote = bytes.get(start).copied();
        let quote = quote.filter(|it| b"\"'`".contains(it));
        let start = start + usize::from(quote.is_some());
        let ends = |it: &u8| it.is_ascii_whitespace() || b"\"'`<;,\\".contains(it);
        let end = bytes[start..].iter().position(ends);
        let end = end.map_or(bytes.len(), |it| start + it);
        let value = &bytes[start..end];
        let is_filled_in_later = matches!(value.first(), Some(b'$' | b'{' | b'%'));
        if value.len() >= VALUE
            && !is_filled_in_later
            && value.iter().any(u8::is_ascii_alphabetic)
            && value.iter().any(u8::is_ascii_digit)
        {
            found.push((start, end));
            after = end;
        }
    }
}

/// Whether the name before this sign is that of a secret.
fn is_secret(text: &[u8], at: usize) -> bool {
    let before = &text[at.saturating_sub(NAME)..at];
    let name = before.iter().rev().copied();
    let name = name.skip_while(|it| matches!(it, b' ' | b'\t' | b'"' | b'\'' | b'\\' | b'`'));
    let name = name.take_while(|it| dashed(*it) || *it == b'.');
    let mut name: Vec<_> = name.filter(|it| plain(*it)).collect();
    name.reverse();
    name.make_ascii_lowercase();
    let has = |wanted: &str| name.windows(wanted.len()).any(|it| it == wanted.as_bytes());
    name.ends_with(b"token") || NAMED.iter().any(|it| has(it))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: &str = "aB3dE5gH7jK9mN2pQ4sT6vW8xY1zC0fL";

    /// Letters and digits that nobody ever got, put together here so that this
    /// file holds no key itself.
    fn any(length: usize) -> String {
        ANY.chars().cycle().take(length).collect()
    }

    fn given(path: &str, text: &str) -> Option<String> {
        without_keys(path, text.to_owned()).map(|it| it.0)
    }

    /// A made-up key for each row of the table.
    fn made_up() -> Vec<String> {
        let (many, base32) = (any(80), "Q3R7Z2K5M4N6P7Q2");
        let mut keys = Vec::new();
        for start in ["AKIA", "ASIA"] {
            keys.push(format!("{start}{base32}"));
        }
        for (start, length) in [
            ("ghp_", 36),
            ("gho_", 36),
            ("ghu_", 36),
            ("ghs_", 36),
            ("ghr_", 40),
            ("github_pat_", 70),
            ("glpat-", 20),
            ("sk-", 20),
            ("sk-ant-api03-", 40),
            ("sk-proj-", 40),
            ("sk-svcacct-", 40),
            ("sk-admin-", 40),
            ("sk-or-v1-", 40),
            ("fw_", 20),
            ("hf_", 34),
            ("xoxb-12345-", 20),
            ("xoxp-", 12),
            ("xapp-1-", 24),
            ("sk_live_", 24),
            ("rk_live_", 24),
            ("whsec_", 32),
            ("lin_api_", 40),
            ("lin_oauth_", 64),
            ("AIza", 35),
            ("ya29.", 30),
            ("GOCSPX-", 28),
            ("npm_", 36),
            ("pypi-", 60),
        ] {
            keys.push(format!("{start}{}", &many[..length]));
        }
        let (a, b, c) = (&many[..12], &many[..22], &many[..43]);
        keys.push(format!("hooks.slack.com/services/T01AB/B02CD/{b}"));
        keys.push(format!("SG.{b}.{c}"));
        keys.push(format!("eyJ{a}.eyJ{b}.{c}"));
        keys
    }

    #[test]
    fn every_kind_of_key_is_taken_out() {
        let far = "a line of text\n".repeat(80 * 1024 / 15);
        for key in made_up() {
            for (path, before, after) in [
                ("notes.txt", "", ""),
                ("src/main.rs", "let it = \"", "\";\nnext"),
                ("a.md", "see ", ", and more"),
                ("a.json", "{\"it\":\"one\\n", "\\ntwo\"}"),
                ("a.ts", "https://example.com/?a=1&key%3D", "&b=2"),
                // Also where nobody looks at first.
                ("long.txt", &far, "\nend"),
            ] {
                let (text, count) =
                    without_keys(path, format!("{before}{key}{after}")).expect("no private key");
                assert_eq!(text, format!("{before}{MASK}{after}"), "{key} in {path}");
                assert_eq!(count, 1, "{key} in {path}");
            }
        }
    }

    #[test]
    fn a_password_in_an_address() {
        for (text, wanted) in [
            (
                "url = postgres://shop:hunter22x@db.example:5432/shop",
                "url = postgres://shop:MASK@db.example:5432/shop",
            ),
            (
                "redis://:p@ss@word1@cache/0 and",
                "redis://:MASK@cache/0 and",
            ),
            (
                "\"https://me:abcdef@example.com\"",
                "\"https://me:MASK@example.com\"",
            ),
        ] {
            let wanted = wanted.replace("MASK", MASK);
            assert_eq!(given("a.rs", text).as_deref(), Some(&*wanted));
        }
        for text in [
            "https://example.com:8080/a@b",
            "http://user@example.com",
            "https://me:$PASSWORD@example.com",
            "https://me:{password}@example.com",
            "https://me:<password>@example.com",
            "https://me:short@example.com",
            "://a:abcdefgh@b",
            "mailto:somebody@example.com",
        ] {
            assert_eq!(given("a.rs", text).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_value_with_the_name_of_a_secret() {
        let value = any(24);
        for (path, before, after) in [
            ("a.json", "{\"api_key\": \"", "\", \"b\": 1}"),
            ("a.json", "{\"apiKey\":\"", "\"}"),
            ("a.json", "{\"it\": \"{\\\"password\\\": \\\"", "\\\"}\"}"),
            ("a.yaml", "db:\n  password: ", "\n  user: me"),
            ("a.yml", "  - secretKey: '", "'"),
            ("a.toml", "client-secret = \"", "\""),
            ("a.ini", "passwd=", "\r\nx=1"),
            ("a.properties", "store.passphrase: ", "\n"),
            ("a.xml", "<accessKey>", "</accessKey>"),
            ("a.xml", "<db password=\"", "\"/>"),
            ("run.sh", "export AWS_SECRET_ACCESS_KEY=", "\n"),
            (".env.example", "SERVICE_AUTH_TOKEN=", "\n"),
            ("example.env", "DB_PASSWORD=", "\n"),
            ("prod.env.example", "DB_PASSWORD=", "\n"),
            (".dev.vars.example", "API_KEY = ", "\n"),
            ("prod.tfvars.example", "db_password = \"", "\"\n"),
            ("settings.yml.dist", "password: ", "\n"),
            ("run.sh.bak", "export DB_PASSWORD=", "\n"),
            ("config.yaml~", "password: ", "\n"),
            ("Procfile", "ENCRYPTION_KEY=", " run"),
            (".profile", "export REFRESH_TOKEN='", "'"),
        ] {
            let found = given(path, &format!("{before}{value}{after}"));
            assert_eq!(found, Some(format!("{before}{MASK}{after}")), "{path}");
        }
        for (path, text) in [
            // In code this is mostly something else.
            ("a.ts", format!("const password = \"{value}\"")),
            ("vite.env.ts", format!("const password = \"{value}\"")),
            ("a.ts.template", format!("const password = \"{value}\"")),
            ("a.json", format!("{{\"name\": \"{value}\"}}")),
            ("a.json", "{\"password\": \"short1\"}".to_owned()),
            (
                "a.json",
                "{\"password\": \"onlylettersandnothingelse\"}".to_owned(),
            ),
            ("a.yaml", "password: ${DB_PASSWORD_OF_SHOP_2}".to_owned()),
            (
                "a.yaml",
                "password: {{ .Values.password2.of.shop }}".to_owned(),
            ),
            ("a.json", format!("{{\"tokenizer\": \"{value}\"}}")),
            (
                "a.txt",
                "The password: ask somebody on the 2nd floor".to_owned(),
            ),
        ] {
            assert_eq!(given(path, &text), Some(text), "{path}");
        }
    }

    /// The first line of a key, without saying it in this file.
    fn first_line(kind: &str) -> String {
        format!("{BEGIN}{kind}-----")
    }

    #[test]
    fn a_private_key_hides_the_file() {
        let key = any(64);
        for kind in [
            "PRIVATE KEY",
            "RSA PRIVATE KEY",
            "EC PRIVATE KEY",
            "OPENSSH PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
            "PGP PRIVATE KEY BLOCK",
        ] {
            let first = first_line(kind);
            for text in [
                format!("{first}\n{key}\n"),
                format!("{first}\r\n{key}\r\n"),
                format!("{{\"key\": \"{first}\\n{key}\\n\"}}"),
                format!("{first}\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,00\n\n{key}"),
                format!("{first}\nVersion: 1\n\n{key}"),
                format!("key: |\n    {first}\n    {key}\n"),
                format!("\"{first}\\n\" +\n  \"{key}\\n\""),
                format!("# {first}\n# {key}"),
                format!("{first}\n{}\n{}\n{}\n", &key[..20], &key[..20], &key[..20]),
                format!("{}{first}\n{key}", "a line\n".repeat(20_000)),
                format!("{first}, as they say. {first}\n{key}"),
                // A patch that takes it away, adds it, or shows what is around.
                format!("@@ -1,3 +0,0 @@\n-{first}\n-{key}\n"),
                format!("-{first}\n-{}\n-{}\n", &key[..32], &key[32..]),
                format!("-key: |\n-    {first}\n-    {key}\n"),
                format!("-{first}\n-Proc-Type: 4,ENCRYPTED\n-DEK-Info: A,00\n-\n-{key}"),
                format!("+{first}\n+{key}\n"),
                format!(" {first}\n {key}\n"),
                format!("-{first}\r\n-{key}\r\n"),
                // In a string that is in another one, and in a page.
                format!("key: \"{{\\\"it\\\": \\\"{first}\\\\n{key}\\\\n\\\"}}\""),
                format!("{first}\\\\\\\\n{key}"),
                format!("{first}\\\\r\\\\n{}\\\\n{}", &key[..32], &key[32..]),
                format!("<key it=\"{first}&#10;{key}&#10;\"/>"),
                format!("<key it=\"{first}&#xD;&#xA;{key}\"/>"),
                format!("{first}&#x0a;Proc-Type: 4,ENCRYPTED&#x0a;&#x0a;{key}"),
            ] {
                assert_eq!(given("notes.txt", &text), None, "{text:.200}");
            }
        }
        for text in [
            // Not a private one.
            format!("{}\n{key}", first_line("CERTIFICATE")),
            format!("{}\n{key}", first_line("PUBLIC KEY")),
            // About one.
            format!(
                "if (text.includes(\"{}\")) return;",
                first_line("PRIVATE KEY")
            ),
            format!("{} is the first line of a key.", first_line("PRIVATE KEY")),
            format!(
                "{}\nand then the key follows in base64",
                first_line("PRIVATE KEY")
            ),
            format!("{}\n...\n", first_line("RSA PRIVATE KEY")),
            format!("-{}\n-...\n-----END", first_line("RSA PRIVATE KEY")),
            first_line("PRIVATE KEY"),
            BEGIN.to_owned(),
        ] {
            assert_eq!(given("a.rs", &text), Some(text));
        }
    }

    #[test]
    fn what_only_looks_a_little_like_one() {
        for text in [
            "disk-usage-of-the-whole-computer",
            "task-sk- sk-short",
            "AKIAQ3R7Z2K5M4N6P7Q2AB",
            "ghp_short",
            "the eyJ of a token",
            "npm_config_registry",
            "xoxb-",
            "caf\u{e9} \u{1f511} no key",
            "sha512-9s+E5kQ1oI0",
        ] {
            for path in ["a.md", "a.json"] {
                assert_eq!(given(path, text).as_deref(), Some(text));
            }
        }
    }

    #[test]
    fn several_keys_and_the_lines_around_them() {
        let (one, two) = (
            format!("ghp_{}", any(36)),
            format!("AKIA{}", "Q3R7Z2K5M4N6P7Q2"),
        );
        let text = format!("a\ntoken: {one}\n\u{e9}{two} {two}\nlast");
        let (text, count) = without_keys("a.yaml", text).expect("no private key");
        assert_eq!(text, format!("a\ntoken: {MASK}\n\u{e9}{MASK} {MASK}\nlast"));
        assert_eq!(count, 3);
    }

    #[test]
    fn what_a_file_has_to_have_itself() {
        assert_eq!(MASK, MASK.to_ascii_lowercase(), "as what is looked for");
        for (text, wanted) in [
            // Nothing of it is in a mask.
            ("token", "token"),
            ("<div>", "<div>"),
            ("a => b", "a => b"),
            ("caf\u{e9} <b", "caf\u{e9} <b"),
            // It can end in one, begin in one, or go around it.
            ("promise<", "promise"),
            ("caf\u{e9}: <left o", "caf\u{e9}: "),
            ("> \u{e9}t\u{e9}", " \u{e9}t\u{e9}"),
            ("key>,", ","),
            (&*format!("a{MASK} long"), " long"),
            (&*format!("long {MASK}a"), "long "),
            // All of it is in one, or more than one of them can be there.
            (MASK, ""),
            ("looks like", ""),
            ("e", ""),
            ("key> and <left", ""),
            ("> long <", ""),
        ] {
            assert_eq!(beside_masks(text), wanted, "{text}");
        }
    }
}
