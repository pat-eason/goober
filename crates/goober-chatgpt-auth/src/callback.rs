//! What the listener makes of the bytes that a stranger sends it.
//!
//! Every program and user on this Mac, and every web page in a browser, can send
//! a request to the port. So this reads as little as it can and answers in two
//! ways only: the one fixed page, for a request with the right `state`, and the
//! same empty 404 for everything else, whatever was wrong with it. Nothing of a
//! request is ever written back, logged or kept, and no HTTP library is used.
//!
//! The order of the checks: one request line `GET <path>?<query> HTTP/1.x`, the
//! exact path, exactly one `Host` equal to `127.0.0.1:<port>`, exactly one
//! `state`, and that `state` compared in constant time. Only then is any other
//! parameter read.

use goober_secrets::Secret;
use subtle::ConstantTimeEq;

use crate::addresses::CALLBACK_PATH;

/// The most that is read of one request.
pub const MAX_REQUEST: usize = 8 * 1024;

/// The answer to everything that is not the callback. The same bytes for a wrong
/// path, method, `Host` or `state`, without any CORS header, so a page learns
/// nothing from it.
pub const NOT_FOUND: &[u8] = b"HTTP/1.1 404 Not Found\r\n\
Content-Length: 0\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\
\r\n";

/// The fixed page for the callback, whatever it carried. It has no script, no
/// link and nothing from the request, and loads nothing.
pub const PAGE: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: text/html; charset=utf-8\r\n\
Content-Length: 137\r\n\
Content-Security-Policy: default-src 'none'\r\n\
Referrer-Policy: no-referrer\r\n\
Cache-Control: no-store\r\n\
X-Content-Type-Options: nosniff\r\n\
Connection: close\r\n\
\r\n\
<!doctype html><meta charset=\"utf-8\"><title>Goober</title>\
<p>Goober has the answer from ChatGPT. You can close this tab and go back.</p>\n";

/// What a callback with the right `state` carried. Each part at most once.
#[derive(Default)]
pub struct Callback {
    pub(crate) code: Option<Secret>,
    pub(crate) error: Option<String>,
    pub(crate) client_id: Option<String>,
    pub(crate) scope: Option<String>,
    /// A part came twice, or the query could not be read.
    pub(crate) malformed: bool,
}

impl std::fmt::Debug for Callback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Callback { .. }")
    }
}

/// What to do with a request.
#[derive(Debug)]
pub enum Verdict {
    /// Not complete yet: read on.
    More,
    /// Anything wrong: the 404, and the window stays open.
    NotFound,
    /// The right `state`: the page, and the window closes.
    Callback(Callback),
}

/// Judge the bytes read so far from one connection.
pub fn judge(read: &[u8], port: u16, state: &Secret) -> Verdict {
    let Some(end) = find(read, b"\r\n\r\n") else {
        return match read.len() < MAX_REQUEST {
            true => Verdict::More,
            false => Verdict::NotFound,
        };
    };
    let Ok(head) = std::str::from_utf8(&read[..end]) else {
        return Verdict::NotFound;
    };
    match parse(head, port, state) {
        Some(callback) => Verdict::Callback(callback),
        None => Verdict::NotFound,
    }
}

fn parse(head: &str, port: u16, state: &Secret) -> Option<Callback> {
    let mut lines = head.split("\r\n");
    let query = request_line(lines.next()?)?;
    let mut hosts = 0;
    for line in lines {
        // Folded lines, bare line ends and lines without a name are refused.
        if line.starts_with([' ', '\t']) || line.contains(['\r', '\n']) {
            return None;
        }
        let (name, value) = line.split_once(':')?;
        if name.is_empty() || name.contains([' ', '\t']) {
            return None;
        }
        if name.eq_ignore_ascii_case("host") {
            hosts += 1;
            if value.trim_matches([' ', '\t']) != format!("127.0.0.1:{port}") {
                return None;
            }
        }
    }
    if hosts != 1 {
        return None;
    }
    // Exactly one `state`, compared before any other value is looked at.
    let mut states = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(name, _)| name == "state")
        .map(|(_, value)| value);
    let given = states.next()?;
    if states.next().is_some() || !same(&given, state.expose()) {
        return None;
    }
    Some(rest(query))
}

/// The query of `GET <path>?<query> HTTP/1.1`, if the path is the callback's.
fn request_line(line: &str) -> Option<&str> {
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || method != "GET" || !["HTTP/1.1", "HTTP/1.0"].contains(&version) {
        return None;
    }
    let (path, query) = target.split_once('?')?;
    (path == CALLBACK_PATH && !query.contains('#')).then_some(query)
}

fn same(given: &str, expected: &str) -> bool {
    bool::from(given.as_bytes().ct_eq(expected.as_bytes()))
}

/// The other parts of a callback whose `state` was right.
fn rest(query: &str) -> Callback {
    let mut callback = Callback::default();
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let slot = match &*name {
            "code" => {
                if callback.code.is_some() {
                    callback.malformed = true;
                }
                callback.code = Some(Secret::new(value.into_owned()));
                continue;
            }
            "error" => &mut callback.error,
            "client_id" => &mut callback.client_id,
            "scope" => &mut callback.scope,
            // `state` was checked, and others mean nothing here.
            _ => continue,
        };
        if slot.is_some() {
            callback.malformed = true;
        }
        *slot = Some(value.into_owned());
    }
    callback
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: u16 = 51000;

    fn state() -> Secret {
        Secret::new("s".repeat(43))
    }

    fn request(line: &str, headers: &str) -> Vec<u8> {
        format!("{line}\r\n{headers}\r\n").into_bytes()
    }

    fn host() -> String {
        format!("Host: 127.0.0.1:{PORT}\r\n")
    }

    fn good_line() -> String {
        format!(
            "GET /auth/callback?code=c0de&state={} HTTP/1.1",
            "s".repeat(43)
        )
    }

    #[test]
    fn the_page_is_fixed_and_its_length_is_right() {
        let text = std::str::from_utf8(PAGE).expect("text");
        let (head, body) = text.split_once("\r\n\r\n").expect("a head");
        assert!(head.contains(&format!("Content-Length: {}\r\n", body.len())));
        for header in [
            "Content-Security-Policy: default-src 'none'",
            "Referrer-Policy: no-referrer",
            "Cache-Control: no-store",
            "Connection: close",
        ] {
            assert!(head.contains(header), "{header}");
        }
        assert!(!text.to_ascii_lowercase().contains("access-control"));
        assert!(!body.contains("<script") && !body.contains("href") && !body.contains("src="));
    }

    #[test]
    fn the_right_callback() {
        let Verdict::Callback(callback) = judge(&request(&good_line(), &host()), PORT, &state())
        else {
            panic!("not taken");
        };
        assert_eq!(callback.code.expect("a code").expose(), "c0de");
        assert!(!callback.malformed);
    }

    #[test]
    fn an_unfinished_request_is_read_on_and_a_long_one_refused() {
        assert!(matches!(judge(b"GET /auth", PORT, &state()), Verdict::More));
        let long = vec![b'a'; MAX_REQUEST];
        assert!(matches!(judge(&long, PORT, &state()), Verdict::NotFound));
    }

    #[test]
    fn everything_wrong_is_not_found() {
        let s = "s".repeat(43);
        let cases = [
            request(&format!("POST /auth/callback?state={s} HTTP/1.1"), &host()),
            request(&format!("HEAD /auth/callback?state={s} HTTP/1.1"), &host()),
            request(
                &format!("OPTIONS /auth/callback?state={s} HTTP/1.1"),
                &host(),
            ),
            request(&format!("get /auth/callback?state={s} HTTP/1.1"), &host()),
            request(&format!("GET /auth/callback/?state={s} HTTP/1.1"), &host()),
            request(&format!("GET /auth/Callback?state={s} HTTP/1.1"), &host()),
            request(&format!("GET //auth/callback?state={s} HTTP/1.1"), &host()),
            request(&format!("GET /auth/callback;x?state={s} HTTP/1.1"), &host()),
            request(
                &format!("GET http://127.0.0.1:{PORT}/auth/callback?state={s} HTTP/1.1"),
                &host(),
            ),
            request(&format!("GET /auth/callback?state={s} HTTP/2"), &host()),
            request(&format!("GET /auth/callback?state={s}  HTTP/1.1"), &host()),
            request("GET /auth/callback HTTP/1.1", &host()),
            request("GET /favicon.ico HTTP/1.1", &host()),
            // Wrong state, a second one, a shorter or longer one.
            request(
                &format!("GET /auth/callback?state={} HTTP/1.1", "t".repeat(43)),
                &host(),
            ),
            request(
                &format!("GET /auth/callback?state={s}&state={s} HTTP/1.1"),
                &host(),
            ),
            request(
                &format!("GET /auth/callback?state={} HTTP/1.1", &s[1..]),
                &host(),
            ),
            request(&format!("GET /auth/callback?state={s}x HTTP/1.1"), &host()),
            request("GET /auth/callback?code=c HTTP/1.1", &host()),
            // Host: none, two, another name, another port, IPv6, a rebinding.
            request(&good_line(), ""),
            request(&good_line(), &format!("{}{}", host(), host())),
            request(&good_line(), &format!("Host: localhost:{PORT}\r\n")),
            request(&good_line(), "Host: 127.0.0.1:1\r\n"),
            request(&good_line(), "Host: 127.0.0.1\r\n"),
            request(&good_line(), &format!("Host: [::1]:{PORT}\r\n")),
            request(&good_line(), &format!("Host: evil.example:{PORT}\r\n")),
            request(
                &good_line(),
                &format!("Host: 127.0.0.1:{PORT}.evil.example\r\n"),
            ),
            // Lines that a careless parser might read another way.
            request(&good_line(), &format!(" {}", host())),
            request(&good_line(), &format!("{}X-Folded: a\r\n b\r\n", host())),
            request(&good_line(), &format!("Host : 127.0.0.1:{PORT}\r\n")),
            request(&good_line(), &format!("{}no colon\r\n", host())),
            format!("{}\n{}\r\n", good_line(), host()).into_bytes(),
            b"\xff\xfe\r\n\r\n".to_vec(),
        ];
        for case in cases {
            let verdict = judge(&case, PORT, &state());
            assert!(
                matches!(verdict, Verdict::NotFound),
                "{:?} gave {verdict:?}",
                String::from_utf8_lossy(&case)
            );
        }
    }

    #[test]
    fn header_names_ignore_case_and_others_are_ignored() {
        let headers =
            format!("host: 127.0.0.1:{PORT}\r\nOrigin: https://evil.example\r\nCookie: a=b\r\n");
        assert!(matches!(
            judge(&request(&good_line(), &headers), PORT, &state()),
            Verdict::Callback(_)
        ));
    }

    #[test]
    fn the_right_state_with_an_error_is_the_callback() {
        let line = format!(
            "GET /auth/callback?error=access_denied&state={} HTTP/1.1",
            "s".repeat(43)
        );
        let Verdict::Callback(callback) = judge(&request(&line, &host()), PORT, &state()) else {
            panic!("not taken");
        };
        assert_eq!(callback.error.as_deref(), Some("access_denied"));
        assert!(callback.code.is_none());
    }

    #[test]
    fn parts_twice_are_malformed() {
        for twice in [
            "code=a&code=b",
            "client_id=a&client_id=b",
            "error=a&error=b",
        ] {
            let line = format!(
                "GET /auth/callback?{twice}&state={} HTTP/1.1",
                "s".repeat(43)
            );
            let Verdict::Callback(callback) = judge(&request(&line, &host()), PORT, &state())
            else {
                panic!("not taken");
            };
            assert!(callback.malformed, "{twice}");
        }
    }

    #[test]
    fn encoded_state_is_decoded_before_it_is_compared() {
        let state = Secret::new("a b+c".to_owned());
        let line = "GET /auth/callback?state=a%20b%2Bc HTTP/1.1";
        assert!(matches!(
            judge(&request(line, &host()), PORT, &state),
            Verdict::Callback(_)
        ));
    }
}
