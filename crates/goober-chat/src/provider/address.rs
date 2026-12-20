//! The address of a LiteLLM proxy, which is the only address that the user
//! chooses. [`Address::parse`] is the one way to get one.

use std::net::{Ipv4Addr, SocketAddr};
use std::{error, fmt};

use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// The only name that stands for this Mac. It is never looked up.
const LOCALHOST: &str = "localhost";
/// The hosts that plain http may go to, as they are typed.
const THIS_MAC: [&str; 3] = [LOCALHOST, "127.0.0.1", "[::1]"];

/// Why a text is no address that a key and a conversation may go to. Says
/// nothing of the text, which can have a password in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// It does not begin with `http://` or `https://`.
    Scheme,
    /// There is a name or a password in it.
    Credentials,
    /// Plain http to something that is not this Mac.
    NotEncrypted,
    /// `0.0.0.0`, which is for listening and is no place to connect to.
    Unspecified,
    /// Anything else, such as a host that is spelled in a way that hides where
    /// it leads.
    Invalid,
}

impl AddressError {
    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Scheme => "address_scheme",
            Self::Credentials => "address_credentials",
            Self::NotEncrypted => "address_not_encrypted",
            Self::Unspecified => "address_unspecified",
            Self::Invalid => "address_invalid",
        }
    }
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scheme => "it has to begin with http:// or https://",
            Self::Credentials => "it can have no name or password in it",
            Self::NotEncrypted => "http only to localhost, 127.0.0.1 or [::1], and https elsewhere",
            Self::Unspecified => "0.0.0.0 is for listening; http://localhost leads to this Mac",
            Self::Invalid => "a host, and a port and a path if need be, in their plain spelling",
        })
    }
}

impl error::Error for AddressError {}

/// Where a proxy is: `https` anywhere, or `http` on this Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// In its one spelling: small letters, without the port that its scheme has
    /// anyway, and without a slash or `/v1` at the end.
    text: String,
    /// Where the host begins in `text`.
    host: usize,
    this_mac: bool,
}

impl Address {
    /// In bytes. Far more than any real one has.
    pub const LONGEST: usize = 500;

    /// Reads what somebody typed.
    ///
    /// What a browser would quietly make something else of is refused, so that
    /// the address on the screen is where everything goes: `http://2130706433`
    /// is 127.0.0.1 to a browser and nothing to this.
    pub fn parse(typed: &str) -> Result<Self, AddressError> {
        let typed = typed.trim();
        let url = Url::parse(typed).map_err(|_| AddressError::Invalid)?;
        let encrypted = match url.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err(AddressError::Scheme),
        };
        if !url.username().is_empty() || url.password().is_some() || has_at(typed) {
            return Err(AddressError::Credentials);
        }
        let host = url.host_str().ok_or(AddressError::Invalid)?;
        if ["0.0.0.0", "[::]"].contains(&host) {
            return Err(AddressError::Unspecified);
        }
        let this_mac = THIS_MAC.contains(&host);
        if !encrypted && !this_mac {
            return Err(AddressError::NotEncrypted);
        }
        let plain = |it: u8| it.is_ascii_alphanumeric() || b"-._~/".contains(&it);
        let path = url.path();
        if typed.len() > Self::LONGEST
            || url.query().is_some()
            || url.fragment().is_some()
            || path.contains("//")
            || !path.bytes().all(plain)
            // Other names of this Mac would have to be looked up.
            || (!this_mac && (host.ends_with('.') || host.ends_with(".localhost")))
        {
            return Err(AddressError::Invalid);
        }
        let start = format!("{}://", url.scheme());
        let port = url.port().map_or(String::new(), |port| format!(":{port}"));
        let mut text = format!("{start}{host}{port}{}", path.trim_end_matches('/'));
        if text != spelled(typed, encrypted) {
            return Err(AddressError::Invalid);
        }
        // Half of LiteLLM's own examples have this at the end.
        if let Some(base) = text.strip_suffix("/v1") {
            text.truncate(base.len());
        }
        Ok(Self {
            text,
            host: start.len(),
            this_mac,
        })
    }

    /// All of it, for showing and for storing.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Without the scheme, such as `localhost:4000`. Never ambiguous: what is
    /// not on this Mac is encrypted.
    pub fn short(&self) -> &str {
        &self.text[self.host..]
    }

    pub fn is_on_this_mac(&self) -> bool {
        self.this_mac
    }

    pub fn is_encrypted(&self) -> bool {
        self.text.starts_with("https://")
    }
}

/// The text with what may be written in more than one way written in one, and
/// nothing else changed.
fn spelled(typed: &str, encrypted: bool) -> String {
    let typed = typed.trim_end_matches('/');
    let host = typed.find("://").map_or(0, |at| at + 3);
    let path = typed[host..].find('/').map_or(typed.len(), |at| host + at);
    let usual = if encrypted { ":443" } else { ":80" };
    let front = typed[..path].to_ascii_lowercase();
    let front = front.strip_suffix(usual).unwrap_or(&front);
    format!("{front}{}", &typed[path..])
}

/// `http://@host` has an empty name, which the parser does not tell.
fn has_at(typed: &str) -> bool {
    let rest = typed.split_once("://").map_or(typed, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', '\\']).next();
    host.is_some_and(|host| host.contains('@'))
}

/// Answers for names when the address is on this Mac. The system is not asked:
/// it can say `::1` first, where another program may listen on the same port.
pub(super) struct NoLookup;

impl Resolve for NoLookup {
    fn resolve(&self, name: Name) -> Resolving {
        let known = name.as_str() == LOCALHOST;
        Box::pin(async move {
            if !known {
                return Err("only localhost is known here".into());
            }
            // Without a port, so that the one of the address is taken.
            let here = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
            Ok(Box::new(std::iter::once(here)) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn litellm_address_rules() {
        for (typed, kept, short) in [
            (
                "https://example.test",
                "https://example.test",
                "example.test",
            ),
            (
                "http://localhost:4000",
                "http://localhost:4000",
                "localhost:4000",
            ),
            (
                "http://127.0.0.1:4000",
                "http://127.0.0.1:4000",
                "127.0.0.1:4000",
            ),
            ("http://[::1]:4000", "http://[::1]:4000", "[::1]:4000"),
            (
                " HTTP://LocalHost:4000/ ",
                "http://localhost:4000",
                "localhost:4000",
            ),
            (
                "https://example.test:443/",
                "https://example.test",
                "example.test",
            ),
            ("http://localhost:80", "http://localhost", "localhost"),
            (
                "https://example.test:8443",
                "https://example.test:8443",
                "example.test:8443",
            ),
            (
                "https://example.test/Team-A/",
                "https://example.test/Team-A",
                "example.test/Team-A",
            ),
            (
                "http://localhost:4000/v1",
                "http://localhost:4000",
                "localhost:4000",
            ),
            (
                "https://example.test/a/v1/",
                "https://example.test/a",
                "example.test/a",
            ),
            (
                "https://10.0.0.5:4000",
                "https://10.0.0.5:4000",
                "10.0.0.5:4000",
            ),
            (
                "https://localhost:4000",
                "https://localhost:4000",
                "localhost:4000",
            ),
        ] {
            let address = Address::parse(typed).expect(typed);
            assert_eq!(
                (address.as_str(), address.short()),
                (kept, short),
                "{typed}"
            );
            // What is stored is read again before each request.
            assert_eq!(Address::parse(kept), Ok(address), "{typed}");
        }
    }

    #[test]
    fn litellm_address_refused() {
        use AddressError::{Credentials, Invalid, NotEncrypted, Scheme, Unspecified};
        let long = format!("https://example.test/{}", "a".repeat(Address::LONGEST));
        for (typed, why) in [
            ("http://example.test", NotEncrypted),
            ("http://192.168.0.7:4000", NotEncrypted),
            ("http://127.0.0.2:4000", NotEncrypted),
            ("http://proxy.localhost:4000", NotEncrypted),
            ("http://localhost.example.test", NotEncrypted),
            ("http://localhost.:4000", NotEncrypted),
            ("http://[::ffff:127.0.0.1]:4000", NotEncrypted),
            ("http://0.0.0.0:4000", Unspecified),
            ("https://[::]:4000", Unspecified),
            ("file:///etc/hosts", Scheme),
            ("ftp://example.test", Scheme),
            ("unix:/tmp/socket", Scheme),
            ("javascript:alert(1)", Scheme),
            ("localhost:4000", Scheme),
            ("https://robin:secret@example.test", Credentials),
            ("https://robin@example.test", Credentials),
            ("http://localhost:4000@example.test", Credentials),
            ("http://@localhost:4000", Credentials),
            ("http://example.test:80@localhost:4000", Credentials),
            // This Mac in spellings that nobody can read.
            ("http://2130706433:4000", Invalid),
            ("http://0x7f.1:4000", Invalid),
            ("http://127.1:4000", Invalid),
            ("http://\u{ff4c}ocalhost:4000", Invalid),
            ("http:/localhost:4000", Invalid),
            ("http:localhost:4000", Invalid),
            ("http:\\\\localhost:4000", Invalid),
            ("http://local\thost:4000", Invalid),
            ("https://exam\nple.test", Invalid),
            ("https://ex\u{430}mple.test", Invalid),
            ("https://proxy.localhost", Invalid),
            ("https://localhost.", Invalid),
            ("https://example.test/?a=1", Invalid),
            ("https://example.test/#a", Invalid),
            ("https://example.test/a//b", Invalid),
            ("https://example.test/a/../b", Invalid),
            ("https://example.test/%2e%2e/b", Invalid),
            ("https://example.test/a b", Invalid),
            ("https://", Invalid),
            ("example.test", Invalid),
            ("", Invalid),
            (&long, Invalid),
        ] {
            assert_eq!(Address::parse(typed), Err(why), "{typed:?}");
        }
    }

    #[test]
    fn where_an_address_is() {
        for (typed, this_mac, encrypted) in [
            ("http://localhost:4000", true, false),
            ("http://[::1]:4000", true, false),
            ("https://localhost:4000", true, true),
            ("https://example.test", false, true),
        ] {
            let address = Address::parse(typed).expect(typed);
            assert_eq!(address.is_on_this_mac(), this_mac, "{typed}");
            assert_eq!(address.is_encrypted(), encrypted, "{typed}");
        }
    }
}
