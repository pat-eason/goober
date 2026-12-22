//! The values that may become arguments of `gh`.
//!
//! They come from the settings of a repository, from the name of a branch, and
//! from an answer of GitHub, so none of them is trusted. Each has to fit a narrow
//! rule. None that does can begin with `-`, so none is an option, and none has a
//! blank, a quote or a character that is not ASCII.

/// A value that does not fit. It is not repeated here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputRefused;

/// A repository at github.com.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Repo {
    owner: String,
    name: String,
}

impl Repo {
    pub fn new(owner: &str, name: &str) -> Result<Self, InputRefused> {
        let good = is_like(owner, 39, |it| it.is_ascii_alphanumeric(), |it| it == b'-')
            && is_like(
                name,
                100,
                |it| it.is_ascii_alphanumeric() || it == b'_',
                |it| b"._-".contains(&it),
            )
            && !ends_with(name, ".lock")
            && !ends_with(name, ".git");
        good.then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
        .ok_or(InputRefused)
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// As people write it: `owner/name`.
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// Whether this is the account that has the repository. GitHub does not tell
    /// capital letters from small ones in names.
    pub(crate) fn is_of(&self, login: &str) -> bool {
        self.owner.eq_ignore_ascii_case(login)
    }
}

/// The name of a branch, without `refs/heads/`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Branch(String);

impl Branch {
    pub fn new(name: &str) -> Result<Self, InputRefused> {
        let good = is_like(
            name,
            200,
            |it| it.is_ascii_alphanumeric(),
            |it| b"._/-".contains(&it),
        ) && !name.contains("..")
            && !name.contains("//")
            && !name.ends_with(['/', '.'])
            && !ends_with(name, ".lock");
        good.then(|| Self(name.to_owned())).ok_or(InputRefused)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The number of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Number(u32);

impl Number {
    const MOST: u32 = 999_999_999;

    pub fn new(number: u64) -> Result<Self, InputRefused> {
        let number = u32::try_from(number).map_err(|_| InputRefused)?;
        (1..=Self::MOST)
            .contains(&number)
            .then_some(Self(number))
            .ok_or(InputRefused)
    }

    /// Digits only, and no zero before them.
    pub fn parse(text: &str) -> Result<Self, InputRefused> {
        let digits = (1..=9).contains(&text.len()) && text.bytes().all(|it| it.is_ascii_digit());
        if !digits || text.starts_with('0') {
            return Err(InputRefused);
        }
        Self::new(text.parse().map_err(|_| InputRefused)?)
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

/// Whether a text begins with a character that may be first, has only those and
/// the ones in `more` after it, and is not longer than this.
fn is_like(text: &str, most: usize, first: fn(u8) -> bool, more: fn(u8) -> bool) -> bool {
    let mut bytes = text.bytes();
    let begins = bytes.next().is_some_and(first);
    begins && text.len() <= most && bytes.all(|it| first(it) || more(it))
}

fn ends_with(text: &str, end: &str) -> bool {
    let at = text.len().checked_sub(end.len());
    let tail = at.and_then(|at| text.as_bytes().get(at..));
    tail.is_some_and(|tail| tail.eq_ignore_ascii_case(end.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// None of these may ever be an argument, whatever it is meant to be.
    const HOSTILE: [&str; 24] = [
        "",
        "-x",
        "--web",
        "-",
        "a b",
        "a;b",
        "$(x)",
        "`x`",
        "a|b",
        "a&b",
        "a'b",
        "a\"b",
        "a\\b",
        "a\nb",
        "a\0b",
        "a\u{430}",
        "\u{430}cme",
        "a\u{200B}b",
        "..",
        ".",
        "x.lock",
        "/x",
        "x/",
        "a:b",
    ];

    #[test]
    fn input_strict() {
        let long = "a".repeat(300);
        for hostile in HOSTILE.into_iter().chain([long.as_str()]) {
            assert_eq!(Repo::new("acme", hostile), Err(InputRefused), "{hostile:?}");
            assert_eq!(Branch::new(hostile), Err(InputRefused), "{hostile:?}");
            assert_eq!(Number::parse(hostile), Err(InputRefused), "{hostile:?}");
            // The dots are fine in a name, but never in that of an account.
            assert_eq!(Repo::new(hostile, "shop"), Err(InputRefused), "{hostile:?}");
        }
        for owner in ["a_b", "a.b", "a/b", &"a".repeat(40)] {
            assert_eq!(Repo::new(owner, "shop"), Err(InputRefused), "{owner}");
        }
        for name in [
            "a/b",
            ".git",
            "shop.git",
            "shop.LOCK",
            ".github",
            &"a".repeat(101),
        ] {
            assert_eq!(Repo::new("acme", name), Err(InputRefused), "{name}");
        }
        for branch in [
            "a..b", "a//b", "a.", "a/b.lock", "@", "a@{1}", "a~1", "a^", "a?", "a*", "a[b", "_a",
        ] {
            assert_eq!(Branch::new(branch), Err(InputRefused), "{branch}");
        }
        for number in ["0", "01", "1e9", "+1", "1.0", "1234567890", " 1", "1 "] {
            assert_eq!(Number::parse(number), Err(InputRefused), "{number}");
        }
        for number in [0, 1_000_000_000, u64::MAX] {
            assert_eq!(Number::new(number), Err(InputRefused), "{number}");
        }
    }

    #[test]
    fn what_fits() {
        let repo = Repo::new("Acme-1", "_shop.web-2").expect("fits");
        assert_eq!(repo.full(), "Acme-1/_shop.web-2");
        assert!(repo.is_of("acme-1") && !repo.is_of("acme"));
        Repo::new(&"a".repeat(39), &"b".repeat(100)).expect("fits");
        for branch in ["main", "feature/one-2_x.y", &"a".repeat(200)] {
            assert_eq!(Branch::new(branch).expect("fits").as_str(), branch);
        }
        assert_eq!(Number::parse("999999999").expect("fits").get(), 999_999_999);
        assert_eq!(Number::parse("41"), Number::new(41));
    }
}
