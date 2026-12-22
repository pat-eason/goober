//! Which `gh` this is.

use std::fmt;

/// The first release in which `gh pr checks` prints JSON with a `bucket`. Before
/// it, the checks could only be read from a table for people.
/// <https://github.com/cli/cli/releases/tag/v2.50.0>
pub const OLDEST: Version = Version(2, 50, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Read what `gh --version` prints, such as `gh version 2.50.0 (2024-05-29)`.
    /// None for anything else, also for a version that is only being made.
    pub fn read(printed: &[u8]) -> Option<Self> {
        let line = printed.split(|it| *it == b'\n').next()?;
        let line = std::str::from_utf8(line).ok()?;
        let rest = line.strip_prefix("gh version ")?;
        let version = rest.split(' ').next()?;
        let mut parts = version.split('.').map(|part| {
            let is_number = (1..=6).contains(&part.len())
                && part.bytes().all(|it| it.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'));
            is_number.then(|| part.parse().ok()).flatten()
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_of_gh() {
        for (printed, version) in [
            (
                "gh version 2.50.0 (2024-05-29)\nhttps://github.com/cli/cli/releases/tag/v2.50.0\n",
                Version(2, 50, 0),
            ),
            ("gh version 2.103.3 (nixpkgs)\n", Version(2, 103, 3)),
            ("gh version 3.0.0", Version(3, 0, 0)),
        ] {
            let read = Version::read(printed.as_bytes()).expect("a version");
            assert_eq!(read, version);
            assert!(read >= OLDEST);
        }
        assert!(Version(2, 49, 9) < OLDEST && Version(1, 99, 0) < OLDEST);
        assert_eq!(OLDEST.to_string(), "2.50.0");
        for other in [
            "",
            "gh version DEV",
            "gh version 2.50",
            "gh version 2.50.0.1",
            "gh version 2.50.0-pre.1",
            "gh version v2.50.0",
            "gh version 02.50.0",
            "gh version 2.+5.0",
            "gh version 9999999.0.0",
            "gh  version 2.50.0",
            "hub version 2.50.0",
            "hello\ngh version 2.50.0",
            "GH version 2.50.0",
        ] {
            assert_eq!(Version::read(other.as_bytes()), None, "{other}");
        }
        assert_eq!(Version::read(b"gh version 2.50.0 \xff"), None);
    }
}
