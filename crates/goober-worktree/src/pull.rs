//! The link of a pull request, as people copy it, and which remote it is about.
//! Nothing of a link is ever an address that something is fetched from: it only says
//! which of the remotes that are there is meant, and the number.

/// As long as any link of one. Nobody copies a longer one.
const LONGEST: usize = 2048;

/// `https://github.com/acme/shop/pull/12`, and every page below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullLink {
    /// In small letters.
    host: String,
    /// `acme/shop`
    repository: String,
    number: u32,
}

impl PullLink {
    /// None when it is another link, or none.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        // With a backslash or a space, programs disagree about where the host ends.
        let is_plain = |it: u8| it.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&it);
        if text.len() > LONGEST || !text.bytes().all(is_plain) {
            return None;
        }
        let (host, path) = text.strip_prefix("https://")?.split_once('/')?;
        let host = host
            .strip_suffix(":443")
            .unwrap_or(host)
            .to_ascii_lowercase();
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let (owner, path) = path.split_once('/')?;
        let (name, path) = path.split_once("/pull/")?;
        let number = number(path.split('/').next()?)?;
        let is_one = is_host(&host) && is_name(owner) && is_name(name);
        is_one.then(|| Self {
            host,
            repository: format!("{owner}/{name}"),
            number,
        })
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    /// Whether the address of a remote, as git has it stored, leads to the same
    /// repository. A name of the user's own for a host, which stands in their
    /// settings of `ssh`, counts as the right one.
    pub fn is_at(&self, address: &str) -> bool {
        let Some((host, path)) = parts_of(address) else {
            return false;
        };
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        path.eq_ignore_ascii_case(&self.repository) && self.is_host(host)
    }

    fn is_host(&self, host: Host<'_>) -> bool {
        let Host { name, by_ssh } = host;
        let name = name.to_ascii_lowercase();
        if name == self.host {
            return true;
        }
        // A number is an address, and nobody calls a host of theirs that.
        let is_alias = !name.contains('.') && name.starts_with(|it: char| it.is_ascii_lowercase());
        by_ssh
            && (is_alias
                || name.strip_prefix("ssh.") == Some(&self.host)
                || name
                    .strip_prefix(&self.host)
                    // A dot would make it a real one, and somebody can own that.
                    .is_some_and(|it| it.starts_with(['-', '_']) && !it.contains('.')))
    }
}

/// The host that the address of a remote leads to, as the user would say it. A name,
/// a password, a port and the rest are not in it. None when it is not reached over
/// https or ssh, or can't be read.
pub fn host_of(address: &str) -> Option<String> {
    parts_of(address).map(|(host, _)| host.name.to_ascii_lowercase())
}

/// With a dot in it, as every host that others can reach. Neither a name and a password
/// nor a port can be in it.
fn is_host(text: &str) -> bool {
    let is_label = |it: &str| {
        let fits = |it: u8| it.is_ascii_lowercase() || it.is_ascii_digit() || it == b'-';
        !it.is_empty() && !it.starts_with('-') && !it.ends_with('-') && it.bytes().all(fits)
    };
    text.contains('.') && text.split('.').all(is_label)
}

/// Of a person, a team or a repository.
fn is_name(text: &str) -> bool {
    let fits = |it: u8| it.is_ascii_alphanumeric() || b"._-".contains(&it);
    let is_folder = text == "." || text == "..";
    !text.is_empty() && !text.starts_with('-') && !is_folder && text.bytes().all(fits)
}

/// Digits only, and no zero before them.
fn number(text: &str) -> Option<u32> {
    let is_one = (1..=9).contains(&text.len()) && text.bytes().all(|it| it.is_ascii_digit());
    let number = is_one.then(|| text.parse().ok()).flatten();
    number.filter(|_| !text.starts_with('0'))
}

struct Host<'a> {
    name: &'a str,
    by_ssh: bool,
}

/// The host and the path of `https://host/path`, `ssh://git@host:22/path` or
/// `git@host:path`. A name, a password and a port are left out.
///
/// Git, `curl` and `ssh` each read an address in their own way, and the user agrees to
/// the host that is found here. So nothing is found in one that can be read in two ways.
fn parts_of(address: &str) -> Option<(Host<'_>, &str)> {
    let (place, path, by_ssh) = if let Some(rest) = address.strip_prefix("https://") {
        let (place, path) = rest.split_once('/')?;
        (place, path, false)
    } else if let Some(rest) = address.strip_prefix("ssh://") {
        let (place, path) = rest.split_once('/')?;
        (place, path, true)
    } else {
        let (place, path) = address.split_once(':')?;
        // With a slash before the colon it is a folder.
        if place.contains('/') || path.starts_with("//") || path.starts_with(':') {
            return None;
        }
        (place, path, true)
    };
    // These begin what is after the host, or are read as something else.
    let is_plain = |it: u8| it.is_ascii_graphic() && !b"\"#<>?[\\]^`{|}".contains(&it);
    if !place.bytes().all(is_plain) {
        return None;
    }
    let (user, host) = match place.split_once('@') {
        Some((user, host)) => (user, host),
        None => ("", place),
    };
    // Git decodes all of it for `ssh`, and only then looks where the host begins.
    if by_ssh && user.contains(['%', ':']) {
        return None;
    }
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let is_name = !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|it| it.is_ascii_alphanumeric() || b"._-".contains(&it));
    let is_port = port.bytes().all(|it| it.is_ascii_digit());
    (is_name && is_port).then_some((Host { name, by_ssh }, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(String, String, u32)> {
        let it = PullLink::read(text)?;
        let number = it.number();
        Some((it.host, it.repository, number))
    }

    #[test]
    fn pull_link() {
        for text in [
            "https://github.com/acme/shop/pull/12",
            " https://github.com/acme/shop/pull/12\n",
            "https://github.com/acme/shop/pull/12/files",
            "https://github.com/acme/shop/pull/12/files/0a1b..2c3d#diff-1",
            "https://github.com/acme/shop/pull/12?w=1",
            "https://GitHub.com/acme/shop/pull/12#issuecomment-1",
        ] {
            let found = ("github.com".to_owned(), "acme/shop".to_owned(), 12);
            assert_eq!(read(text), Some(found), "{text}");
        }
        let same = read("https://github.com/pull/pull/pull/3").expect("one");
        assert_eq!((same.1.as_str(), same.2), ("pull/pull", 3));
        let own = read("https://git.example.com/acme/shop/pull/1").expect("one");
        assert_eq!(own.0, "git.example.com");
        for text in [
            "",
            "12",
            "acme/shop#12",
            "http://github.com/acme/shop/pull/12",
            "https://github.com/acme/shop/issues/12",
            "https://github.com/acme/shop/pulls",
            "https://github.com/acme/shop/pull",
            "https://github.com/acme/shop/pull/",
            "https://github.com/acme/shop/pull/new",
            "https://github.com/acme/shop/pull/012",
            "https://github.com/acme/shop/pull/12345678901",
            "https://github.com/-acme/shop/pull/12",
            "https://github.com/acme/../pull/12",
            "https://github.com//shop/pull/12",
            "https://me:pw@github.com/acme/shop/pull/12",
            "https://github.com\\@evil.example/acme/shop/pull/12",
            "https://github.com:8443/acme/shop/pull/12",
            "https://github/acme/shop/pull/12",
            "https://github..com/acme/shop/pull/12",
            "https://github.com/acme/shop/pull/+12",
            "https://github.com/acme/sh%6Fp/pull/12",
            "see https://github.com/acme/shop/pull/12",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn pull_host() {
        for (address, host) in [
            (
                "https://me:pw@GitHub.com:443/acme/shop.git",
                Some("github.com"),
            ),
            ("git@github.com-work:acme/shop.git", Some("github.com-work")),
            ("ssh://git@code.example:2222/~/shop", Some("code.example")),
            ("https://github.com@evil.example/x", Some("evil.example")),
            ("https://a%40b:pw@github.com/x", Some("github.com")),
            // Git asks evil.example for all of these.
            ("https://evil.example?@github.com/acme/shop", None),
            ("https://evil.example#@github.com/acme/shop", None),
            ("https://evil.example\\@github.com/acme/shop", None),
            ("ssh://git@evil.example%2Fx@github.com/acme/shop", None),
            ("ssh://git%40evil.example%2F@github.com/acme/shop", None),
            // And these can be read in two ways.
            ("https://a@evil.example@github.com/acme/shop", None),
            ("ssh://git@evil.example:22@github.com/acme/shop", None),
            ("ssh://git:22@github.com/acme/shop", None),
            ("git@evil.example@github.com:acme/shop", None),
            ("ssh://git@[2001:db8::a]:22/acme/shop", None),
            ("[github.com:22]:acme/shop", None),
            ("https://github.com\t/acme/shop", None),
            ("https://github.com%2eevil.example/acme/shop", None),
            ("https://g\u{456}thub.com/acme/shop", None),
            ("ssh://-oProxyCommand=x/acme/shop", None),
            ("https://github.com", None),
            ("ssh://git@code.example:x/shop", None),
            ("http://github.com/acme/shop", None),
            ("git://github.com/acme/shop", None),
            ("ext::sh -c x", None),
            ("file:///x", None),
            ("/x/y:z", None),
            ("../x", None),
            ("", None),
        ] {
            assert_eq!(host_of(address).as_deref(), host, "{address}");
        }
    }

    #[test]
    fn pull_link_and_its_remote() {
        let it = PullLink::read("https://github.com/acme/shop.web/pull/12").expect("one");
        for address in [
            "https://github.com/acme/shop.web",
            "https://github.com/acme/shop.web.git",
            "https://github.com/Acme/Shop.Web/",
            "https://me@github.com/acme/shop.web.git",
            "https://me:pw@github.com:443/acme/shop.web.git",
            "git@github.com:acme/shop.web.git",
            "git@github.com:/acme/shop.web.git",
            "github.com:acme/shop.web",
            "ssh://git@github.com/acme/shop.web.git",
            "ssh://git@ssh.github.com:443/acme/shop.web.git",
            // As people name one of two accounts.
            "git@github.com-work:acme/shop.web.git",
            "git@github.com_work:acme/shop.web.git",
            "git@work:acme/shop.web.git",
        ] {
            assert!(it.is_at(address), "{address}");
        }
        for address in [
            "",
            "https://github.com/acme/shop",
            "https://github.com/acme/shop.web/more",
            "https://github.com/other/shop.web",
            "https://github.com.evil.example/acme/shop.web",
            "https://github.com-work/acme/shop.web",
            "https://work/acme/shop.web",
            "https://evil.example/acme/shop.web",
            "https://github.com@evil.example/acme/shop.web",
            "git@evil.example:acme/shop.web.git",
            "git@github.com.evil.example:acme/shop.web.git",
            "git@github.com-evil.example:acme/shop.web.git",
            "ssh://git@github.com_evil.example/acme/shop.web.git",
            "ssh://git@github.com:x/acme/shop.web",
            // 1.2.3.4, in two ways.
            "ssh://git@16909060/acme/shop.web",
            "git@0x01020304:acme/shop.web",
            "ssh://git@[2001:db8::a]:22/acme/shop.web",
            "https://evil.example?@github.com/acme/shop.web",
            "ssh://git@evil.example%2Fx@github.com/acme/shop.web",
            "http://github.com/acme/shop.web",
            "file:///acme/shop.web",
            "/acme/shop.web",
            "../acme/shop.web",
            "ext::sh -c x github.com/acme/shop.web",
        ] {
            assert!(!it.is_at(address), "{address}");
        }
    }
}
