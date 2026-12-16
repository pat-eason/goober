//! Names of folders, branches and other refs.

use crate::error::Refused;

/// The longest name of a folder. Branches and paths are made from two of them.
const FOLDER: usize = 48;

/// The longest name of a branch. Git keeps it as the name of a file, and adds
/// `.lock` to that for a moment.
pub const BRANCH_BYTES: usize = 240;

/// The longest name of any ref that may be asked for.
const REF_BYTES: usize = 1000;

/// The name of the folder for something that people call `name`: the same
/// letters and digits as far as a plain name can have them, with one dash for
/// whatever is in between. It always matches `^[a-z0-9][a-z0-9_-]*$`.
///
/// `otherwise` is used when there are letters in the name, but none of those.
/// A name that says nothing, or that looks like an option or like the name of a
/// build worktree, is refused.
pub fn folder_name(name: &str, otherwise: &str) -> Result<String, Refused> {
    if name.starts_with('-') || name.contains("--") || !name.contains(char::is_alphanumeric) {
        return Err(Refused::new(
            "workspace_name_invalid",
            "name: a folder is named after it, so it needs a letter or digit, and may not start \
             with a dash or have two dashes in a row",
        ));
    }
    let mut folder = String::new();
    for letter in name.chars() {
        match plain(letter) {
            Some(plain) => folder.push_str(plain),
            None if letter.is_ascii_alphanumeric() || letter == '_' => {
                folder.push(letter.to_ascii_lowercase());
            }
            None if !folder.ends_with('-') => folder.push('-'),
            None => {}
        }
    }
    // All of it is ASCII by now.
    let folder = folder.trim_start_matches(['-', '_']);
    let folder = &folder[..folder.len().min(FOLDER)];
    let folder = folder.trim_end_matches(['-', '_']);
    Ok(if folder.is_empty() { otherwise } else { folder }.to_owned())
}

/// The letters that stand for one with an accent. Nothing for an accent that is
/// a character of its own.
fn plain(letter: char) -> Option<&'static str> {
    Some(match letter.to_lowercase().next().unwrap_or(letter) {
        '\u{300}'..='\u{36f}' => "",
        '\u{e0}'..='\u{e3}' | '\u{e5}' => "a",
        '\u{e4}' | '\u{e6}' => "ae",
        '\u{e7}' => "c",
        '\u{e8}'..='\u{eb}' => "e",
        '\u{ec}'..='\u{ef}' => "i",
        '\u{f1}' => "n",
        '\u{f2}'..='\u{f5}' => "o",
        '\u{f6}' | '\u{f8}' | '\u{153}' => "oe",
        '\u{f9}'..='\u{fb}' => "u",
        '\u{fc}' => "ue",
        '\u{fd}' | '\u{ff}' => "y",
        '\u{df}' => "ss",
        _ => return None,
    })
}

/// A branch to make, without `refs/heads/`.
pub fn check_branch_name(name: &str) -> Result<(), Refused> {
    if name.len() > BRANCH_BYTES || name == "HEAD" || name.starts_with("refs/") || !is_ref(name) {
        return Err(Refused::new(
            "branch_invalid",
            "branch: git does not allow this name for a branch",
        ));
    }
    Ok(())
}

/// A branch, tag or commit to start from. Refuses what git would read as an
/// option or as an expression.
pub fn check_ref_name(name: &str) -> Result<(), Refused> {
    if name.len() > REF_BYTES || !is_ref(name) {
        return Err(Refused::new(
            "base_ref_invalid",
            "base_ref: has to be the name of a branch or tag, or the id of a commit",
        ));
    }
    Ok(())
}

/// The rules of `git check-ref-format --allow-onelevel`, and no dash at the
/// start.
fn is_ref(name: &str) -> bool {
    let character = |it: char| !it.is_control() && !" ~^:?*[\\".contains(it);
    let part = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock");
    !name.starts_with('-')
        && name != "@"
        && !name.contains("..")
        && !name.contains("@{")
        && !name.ends_with('.')
        && name.chars().all(character)
        && name.split('/').all(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_after_things() {
        for (name, folder) in [
            ("shop", "shop"),
            ("Shop", "shop"),
            ("x.lock", "x-lock"),
            ("Fix the cart", "fix-the-cart"),
            ("Fix \u{2014} the cart!", "fix-the-cart"),
            ("a - b", "a-b"),
            ("../../etc", "etc"),
            ("a/../b", "a-b"),
            ("_x_", "x"),
            ("under_score", "under_score"),
            ("Caf\u{e9}", "cafe"),
            ("Cafe\u{301}", "cafe"),
            ("\u{dc}bersicht", "uebersicht"),
            ("\u{30d7}\u{30ed}", "project-1"),
            (".git", "git"),
            ("a\n b", "a-b"),
        ] {
            assert_eq!(
                folder_name(name, "project-1").as_deref(),
                Ok(folder),
                "{name}"
            );
        }
        for name in ["", ".", "..", "-x", "a--b", "--", " ", "\u{2014}", "___"] {
            let refused = folder_name(name, "project-1").expect_err(name);
            assert_eq!(refused.code, "workspace_name_invalid", "{name}");
        }
    }

    #[test]
    fn folders_always_have_a_safe_name() {
        let safe = |name: &str| {
            let mut bytes = name.bytes();
            let first = bytes.next().is_some_and(|it| it.is_ascii_alphanumeric());
            first
                && !name.contains("--")
                && name.len() <= FOLDER
                && name
                    .bytes()
                    .all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || b"_-".contains(&it))
        };
        let odd = [
            "a",
            "Z",
            "9",
            "_",
            "-",
            ".",
            " ",
            "/",
            "\u{e9}",
            "\u{301}",
            "\u{4e00}",
            "\0",
            "\u{202e}",
            "\u{130}",
            "\u{1f600}",
        ];
        for a in odd {
            for b in odd {
                for c in odd {
                    let name = format!("{a}{b}{c}").repeat(20);
                    if let Ok(folder) = folder_name(&name, "project-1") {
                        assert!(safe(&folder), "{name:?} became {folder:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn refs() {
        for good in [
            "main",
            "origin/main",
            "refs/heads/main",
            "v1.2",
            "feature/caf\u{e9}",
            "a-b",
            "@a",
            "0123456789abcdef",
        ] {
            assert_eq!(check_ref_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "-x",
            "--upload-pack=x",
            "a..b",
            "main~1",
            "main^{tree}",
            ":/text",
            "HEAD@{1}",
            "@",
            "a b",
            "a\nb",
            "a\0b",
            "a.lock",
            "a.lock/b",
            ".a",
            "a/.b",
            "a//b",
            "/a",
            "a/",
            "a.",
            "a*",
            "a[b",
            "a\\b",
            &"x".repeat(1001),
        ] {
            assert!(check_ref_name(bad).is_err(), "{bad:?}");
            assert!(check_branch_name(bad).is_err(), "{bad:?}");
        }
        for bad in ["HEAD", "refs/heads/x", &"x".repeat(241)] {
            assert!(check_branch_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(check_branch_name("goober/x"), Ok(()));
    }
}
