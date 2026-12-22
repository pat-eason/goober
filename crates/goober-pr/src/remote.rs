//! Which repository at GitHub a remote is.

use crate::input::{InputRefused, Repo};

/// What the address of a remote leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remote {
    GitHub(Repo),
    /// It is at github.com, but its name has something in it that Goober does
    /// not pass on.
    Refused,
    /// It is somewhere else, or written in a way that Goober does not read.
    Elsewhere,
}

/// Read the address as git has it stored, in one of the three ways in which
/// people write one of github.com. Anything more in it, such as a password or a
/// port, makes it another address.
pub fn remote(address: &str) -> Remote {
    let begins = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ];
    let Some(path) = begins.iter().find_map(|it| address.strip_prefix(it)) else {
        return Remote::Elsewhere;
    };
    let path = path.strip_suffix(".git").unwrap_or(path);
    let Some((owner, name)) = path.split_once('/').filter(|(_, it)| !it.contains('/')) else {
        return Remote::Elsewhere;
    };
    match Repo::new(owner, name) {
        Ok(repo) => Remote::GitHub(repo),
        Err(InputRefused) => Remote::Refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_parse() {
        let shop = Remote::GitHub(Repo::new("acme", "shop.web").expect("fits"));
        for address in [
            "https://github.com/acme/shop.web",
            "https://github.com/acme/shop.web.git",
            "git@github.com:acme/shop.web",
            "git@github.com:acme/shop.web.git",
            "ssh://git@github.com/acme/shop.web",
            "ssh://git@github.com/acme/shop.web.git",
        ] {
            assert_eq!(remote(address), shop, "{address}");
        }
        for address in [
            "",
            "http://github.com/a/b",
            "https://github.com.evil.com/a/b",
            "https://evil.com/github.com/a/b",
            "https://user:pw@github.com/a/b",
            "https://user@github.com/a/b",
            "https://github.com:8080/a/b",
            "https://github.com:443/a/b",
            "https://GitHub.com/a/b",
            "https://www.github.com/a/b",
            "https://github.example.com/a/b",
            "git@github.com:a/b/c",
            "https://github.com/a/b/",
            "https://github.com/a",
            "https://github.com//b/c",
            "git@evil.com:a/b",
            "other@github.com:a/b",
            "ssh://git@evil.com/a/b",
            "ssh://github.com/a/b",
            "ssh://git@github.com:22/a/b",
            "git://github.com/a/b",
            "git+ssh://git@github.com/a/b",
            "file:///srv/a/b",
            "/srv/a/b",
            "../a/b",
            "ext::sh -c x",
            " https://github.com/a/b",
        ] {
            assert_eq!(remote(address), Remote::Elsewhere, "{address}");
        }
        for address in [
            "https://github.com/a/b?c",
            "https://github.com/a/b#c",
            "https://github.com/a/b ",
            "https://github.com/a/b\nx",
            "https://github.com/-x/b",
            "https://github.com/a/--web",
            "https://github.com//b",
            "https://github.com/a/",
            "https://github.com/a/.git",
            "https://github.com/a/b.git.git",
            "https://github.com/a/..",
            "git@github.com:a/\u{431}",
        ] {
            assert_eq!(remote(address), Remote::Refused, "{address}");
        }
    }
}
