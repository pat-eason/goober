//! Links that other people wrote.
//!
//! A link is only given on when it is plain to see where it leads. All others are
//! left out, and nothing is repaired: a repaired link is one that nobody wrote.
//! Goober opens none by itself. The app shows the host first, and its main
//! process has rules of its own.

use crate::Limits;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub address: String,
    /// In small letters. A name with other than plain letters is in it as it is
    /// written in an address, with `xn--`.
    pub host: String,
}

/// The link, if it is an `https` address of a named host, without a name or a
/// password and without a port of its own.
pub fn link(text: &str) -> Option<Link> {
    if text.len() > Limits::LINK {
        return None;
    }
    // Everything else belongs in an address in another form. With a backslash or
    // a line break, programs disagree about where the host ends.
    let plain = |it: u8| it.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&it);
    if !text.bytes().all(plain) {
        return None;
    }
    let rest = text.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let place = &rest[..end];
    let host = place.strip_suffix(":443").unwrap_or(place);
    let host = host.to_ascii_lowercase();
    is_name(&host).then(|| Link {
        address: text.to_owned(),
        host,
    })
}

/// Whether this is the name of a host, with a dot in it. A browser takes one
/// that ends in a number for an IP address, in whatever form.
fn is_name(host: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || it == b'-')
    };
    let mut labels = host.rsplit('.');
    let last = labels.next().unwrap_or_default();
    let is_number = last.starts_with(|it: char| it.is_ascii_digit());
    host.len() <= 253 && host.contains('.') && !is_number && is_label(last) && labels.all(is_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_that_are_given_on() {
        for (text, host) in [
            ("https://github.com/acme/shop/pull/41", "github.com"),
            ("https://github.com:443/acme/shop", "github.com"),
            ("https://CI.Example.com?a=b#c", "ci.example.com"),
            ("https://ci.example.com", "ci.example.com"),
            ("https://xn--exmple-4nf.com/x", "xn--exmple-4nf.com"),
            ("https://3m.example/a@b:c", "3m.example"),
        ] {
            let found = link(text).expect(text);
            assert_eq!((found.address.as_str(), found.host.as_str()), (text, host));
        }
        let longest = format!("https://a.example/{}", "x".repeat(Limits::LINK - 18));
        assert_eq!(longest.len(), Limits::LINK);
        assert!(link(&longest).is_some() && link(&format!("{longest}x")).is_none());
    }

    #[test]
    fn links_that_are_not() {
        for text in [
            "",
            "https://",
            "https:///x",
            "http://github.com/x",
            "HTTPS://github.com/x",
            "javascript:alert(1)",
            "file:///etc/hosts",
            "//github.com/x",
            "github.com/x",
            " https://github.com/x",
            "https://name@github.com/x",
            "https://name:pw@github.com/x",
            "https://@github.com/x",
            "https://github.com@evil.example/x",
            "https://github.com:8443/x",
            "https://github.com:/x",
            "https://github.com:0443/x",
            "https://github.com\\@evil.example/x",
            "https://evil.example\\.github.com/x",
            "https://127.0.0.1/x",
            "https://2130706433/x",
            "https://0x7f.1/x",
            "https://a.0x7f/x",
            "https://[::1]/x",
            "https://localhost/x",
            "https://github.com./x",
            "https://github..com/x",
            "https://-a.example/x",
            "https://a_b.example/x",
            "https://git\u{4bb}ub.com/x",
            "https://github.com/a b",
            "https://github.com/a\nb",
            "https://github.com/\u{202E}x",
            "https://github.com/<b>",
        ] {
            assert_eq!(link(text), None, "{text}");
        }
        let long = format!("https://{}.example/", "a".repeat(64));
        assert_eq!(link(&long), None);
        assert_eq!(
            link(&format!("https://a.example/{}", "x".repeat(3_000))),
            None
        );
    }
}
