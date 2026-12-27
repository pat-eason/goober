//! Text that looks like a key.
//!
//! What somebody else than the user writes is stored without it, and nobody else
//! gets to read one that the user typed. This knows the shapes of common keys. It
//! doesn't find a password in a sentence, and it can take something for a key
//! that is none.
//!
//! Every line stays a line, so that lines can still be counted.

use std::borrow::Cow;

use super::lines::lines;

/// What stands where a key was.
pub(super) const LEFT_OUT: &str = "<left out: looks like a key>";

/// What the rest of a key can be made of.
type Letters = fn(u8) -> bool;

fn plain(it: u8) -> bool {
    it.is_ascii_alphanumeric()
}

/// Of a word, with dashes.
fn word(it: u8) -> bool {
    plain(it) || matches!(it, b'_' | b'-')
}

fn dashed(it: u8) -> bool {
    plain(it) || it == b'-'
}

fn base64(it: u8) -> bool {
    plain(it) || matches!(it, b'+' | b'/' | b'=')
}

fn capital(it: u8) -> bool {
    it.is_ascii_uppercase() || matches!(it, b'2'..=b'7')
}

/// How a key starts, what follows, and how many of that there are at least.
const SHAPES: &[(&str, Letters, usize)] = &[
    ("AKIA", capital, 16),
    ("ASIA", capital, 16),
    ("ghp_", plain, 36),
    ("gho_", plain, 36),
    ("ghu_", plain, 36),
    ("ghs_", plain, 36),
    ("ghr_", plain, 36),
    ("github_pat_", word, 60),
    ("glpat-", word, 20),
    ("sk-", word, 20),
    ("fw_", plain, 20),
    ("hf_", plain, 30),
    ("xoxa-", dashed, 10),
    ("xoxb-", dashed, 10),
    ("xoxe-", dashed, 10),
    ("xoxp-", dashed, 10),
    ("xoxr-", dashed, 10),
    ("xoxs-", dashed, 10),
    ("xapp-", dashed, 22),
    ("sk_live_", plain, 16),
    ("rk_live_", plain, 16),
    ("whsec_", base64, 24),
    ("lin_api_", plain, 32),
    ("lin_oauth_", plain, 32),
    ("AIza", word, 35),
    ("ya29.", word, 20),
    ("GOCSPX-", word, 20),
    ("npm_", plain, 36),
    ("pypi-", word, 50),
];

/// Those with a dot or a slash in between: how one starts, and how many letters
/// each further part has at least.
const PARTED: &[(&str, u8, &[usize])] = &[
    ("SG.", b'.', &[16, 16]),
    ("eyJ", b'.', &[10, 10, 20]),
    ("hooks.slack.com/services/T", b'/', &[2, 2, 20]),
];

/// The text without what looks like a key, or the text itself when there is
/// nothing like that.
pub(super) fn masked(text: &str) -> Cow<'_, str> {
    let blocks = private_keys(text);
    let mut out = String::new();
    let mut found = false;
    for (at, line) in lines(text).enumerate() {
        if blocks.iter().any(|(from, to)| (*from..=*to).contains(&at)) {
            found = true;
            out.push_str(LEFT_OUT);
            out.push_str(if line.ends_with('\n') { "\n" } else { "" });
            continue;
        }
        let without = masked_line(line);
        found |= matches!(without, Cow::Owned(_));
        out.push_str(&without);
    }
    match found {
        true => Cow::Owned(out),
        false => Cow::Borrowed(text),
    }
}

pub(super) fn has_private_key(text: &str) -> bool {
    !private_keys(text).is_empty()
}

fn masked_line(line: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut from = 0;
    let mut at = 0;
    while at < line.len() {
        match line
            .is_char_boundary(at)
            .then(|| key_at(line, at))
            .flatten()
        {
            Some((start, end)) => {
                out.push_str(&line[from..start]);
                out.push_str(LEFT_OUT);
                from = end;
                at = end;
            }
            None => at += 1,
        }
    }
    if out.is_empty() {
        return Cow::Borrowed(line);
    }
    out.push_str(&line[from..]);
    Cow::Owned(out)
}

/// How many of these there are at the start.
fn count(text: &[u8], letters: Letters) -> usize {
    text.iter().take_while(|it| letters(**it)).count()
}

/// From where to where there is a key that shows itself at `at`.
fn key_at(line: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let rest = &line[at..];
    if let Some((from, length)) = rest.strip_prefix("://").and_then(password) {
        let start = at + 3 + from;
        return Some((start, start + length));
    }
    // So that `task-` is no `sk-`.
    if at > 0 && plain(bytes[at - 1]) {
        return None;
    }
    for (start, letters, least) in SHAPES {
        if let Some(rest) = rest.strip_prefix(start) {
            let many = count(rest.as_bytes(), *letters);
            if many >= *least {
                return Some((at, at + start.len() + many));
            }
        }
    }
    for (start, between, parts) in PARTED {
        let Some(rest) = rest.strip_prefix(start) else {
            continue;
        };
        let mut length = 0;
        let fits = parts.iter().enumerate().all(|(part, least)| {
            let rest = &rest.as_bytes()[length..];
            let gap = usize::from(part > 0);
            if part > 0 && rest.first() != Some(between) {
                return false;
            }
            let rest = &rest[gap..];
            // A long word can begin like this in a thousand places. Then it is
            // not read to its end from each.
            let most = if part > 0 { rest.len() } else { 2_000 };
            let many = count(&rest[..most.min(rest.len())], word);
            length += gap + many;
            many >= *least
        });
        if fits {
            return Some((at, at + start.len() + length));
        }
    }
    None
}

/// Where the password is in what follows the `://` of an address, and how long
/// it is. One with `$`, `{` or `<` in it is a placeholder.
fn password(rest: &str) -> Option<(usize, usize)> {
    let end = rest.find(|it: char| it.is_whitespace() || matches!(it, '/' | '"' | '\'' | '`'));
    let (who, host) = rest[..end.unwrap_or(rest.len())].rsplit_once('@')?;
    let (name, password) = who.split_once(':')?;
    let is_one = password.chars().count() >= 6
        && !password.contains(['$', '{', '<'])
        && host.starts_with(|it: char| it.is_alphanumeric() || it == '[');
    is_one.then_some((name.len() + 1, password.len()))
}

/// The first and the last line of each private key, counted from 0.
fn private_keys(text: &str) -> Vec<(usize, usize)> {
    const LONGEST: usize = 400;
    let all: Vec<&str> = lines(text).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let Some(after) = begins_private_key(all[at]) else {
            at += 1;
            continue;
        };
        let mut letters = 0;
        let mut last = at;
        for (line, says) in all.iter().enumerate().skip(at).take(LONGEST) {
            // Another one begins.
            if line > at && begins_private_key(says).is_some() {
                break;
            }
            let says = if line == at { after } else { says };
            let (says, ends) = match says.split_once("-----END") {
                Some((before, _)) => (before, true),
                None => (says, false),
            };
            let runs = says.as_bytes().split(|it| !base64(*it));
            let many: usize = runs.map(<[u8]>::len).filter(|it| *it >= 16).sum();
            letters += many;
            if many > 0 || ends {
                last = line;
            }
            if ends {
                break;
            }
        }
        if letters >= 40 {
            found.push((at, last));
            at = last;
        }
        at += 1;
    }
    found
}

/// What follows in a line that says that a private key begins.
fn begins_private_key(line: &str) -> Option<&str> {
    let mut rest = line;
    while let Some((_, after)) = rest.split_once("-----BEGIN ") {
        if let Some((label, after)) = after.split_once("-----") {
            let label = label.strip_suffix(" BLOCK").unwrap_or(label);
            if label.ends_with("PRIVATE KEY") {
                return Some(after);
            }
        }
        rest = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys that are none, each in two parts, so that no scanner takes this file
    /// for a leak.
    fn some_keys() -> Vec<String> {
        [
            ("AK", "IAQWERTYUIOPASDFGH"),
            ("gh", "p_abcdefghij0123456789abcdefghij0123456789"),
            (
                "github_",
                "pat_0123456789_abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnop",
            ),
            ("sk", "-ant-api03-abcdefghij_0123456789"),
            ("xo", "xb-0123456789-abcdef"),
            ("xa", "pp-1-A0123456789-0123456789abc"),
            ("sk_", "live_0123456789abcdef"),
            ("lin_", "api_0123456789abcdef0123456789abcdef"),
            ("AI", "zaSy0123456789abcdefghijklmnopqrstuvw"),
            ("SG", ".0123456789abcdef.0123456789abcdef"),
            (
                "ey",
                "JhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.0123456789abcdefghijkl",
            ),
            (
                "hooks.slack.com",
                "/services/T0123/B0123/abcdefghijklmnopqrstuv",
            ),
        ]
        .map(|(start, rest)| format!("{start}{rest}"))
        .to_vec()
    }

    #[test]
    fn a_key_is_left_out() {
        for key in some_keys() {
            for (before, after) in [
                ("", ""),
                ("TOKEN=\"", "\" # it"),
                ("- `", "`\n"),
                ("\u{e4}", "\u{e4}"),
            ] {
                let line = format!("{before}{key}{after}");
                let without = format!("{before}{LEFT_OUT}{after}");
                assert_eq!(masked(&line), without, "{line}");
                assert_eq!(masked(&without), without, "once is enough");
            }
        }
        let two = format!("{} {}\n", some_keys()[0], some_keys()[1]);
        assert_eq!(masked(&two), format!("{LEFT_OUT} {LEFT_OUT}\n"));
        let with = |password: &str| format!("postgres://app:{password}@db.example/plan");
        assert_eq!(masked(&with("hunter22")), with(LEFT_OUT));
        assert_eq!(masked(&with("a@b:c-d")), with(LEFT_OUT));
    }

    #[test]
    fn what_is_no_key_stays() {
        for text in [
            "task-management-for-the-whole-team",
            "the desk-lamp-that-nobody-needs-anymore",
            "sk-short",
            "AKIA is how they start",
            "postgres://app:${PASSWORD}@db.example/plan",
            "postgres://app:{password}@db.example/plan",
            "postgres://app:<password>@db.example/plan",
            "https://example.com/a:b@c",
            "https://example.com",
            "ssh://git@example.com:2222/plan",
            "eyJ.eyJ.x",
            "-----BEGIN PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----\n",
            "-----BEGIN PRIVATE KEY----- is what stands at the top of one\n",
            "",
            "\n\n",
        ] {
            assert!(matches!(masked(text), Cow::Borrowed(_)), "{text}");
            assert!(!has_private_key(text), "{text}");
        }
        // Of a certificate nothing is private.
        let body = "MIIB0123456789abcdefghij+/".repeat(4);
        let public = format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\n");
        assert_eq!(masked(&public), public);
    }

    #[test]
    fn a_private_key_is_left_out_with_all_its_lines() {
        let body = "MIIB0123456789abcdefghij+/abcdefgh";
        for (label, block) in [("", ""), ("RSA ", ""), ("OPENSSH ", ""), ("PGP ", " BLOCK")] {
            let head = format!("-----BEGIN {label}PRIVATE KEY{block}-----");
            let end = format!("-----END {label}PRIVATE KEY{block}-----");
            let text = format!("One\n{head}\nProc-Type: 4\n\n{body}\n{body}\n{end}\nTwo\n");
            assert!(has_private_key(&text));
            let all = format!("{LEFT_OUT}\n").repeat(6);
            assert_eq!(masked(&text), format!("One\n{all}Two\n"));
            // In one line, as it is in a file of settings, and cut off.
            let text = format!("KEY=\"{head}\\n{body}\\n{body}\\n{end}\"\nTwo\n");
            assert_eq!(masked(&text), format!("{LEFT_OUT}\nTwo\n"));
            let text = format!("{head}\n{body}\n{body}\nTwo");
            let all = format!("{LEFT_OUT}\n").repeat(3);
            assert_eq!(masked(&text), format!("{all}Two"));
        }
    }
}
