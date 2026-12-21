//! A stub of OpenAI's sign-in server on this Mac, and a browser that plays the
//! user, for tests. Only in builds for tests: nothing here is in a release
//! build, which `scripts/check-release-features.sh` makes sure of.
//!
//! The stub checks what the real server would: the authorize address (PKCE
//! S256, `state`, `nonce`, the scopes, the resource and the host id), and at the
//! token endpoint the code, the client, the redirect address and the verifier.
//! A code works once. Tests change what it answers through [`Script`].

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

use crate::addresses::{CALLBACK_PATH, Endpoints, REGISTER_CLIENT, RESOURCE, SCOPES, STUB_MARK};
use crate::id_token;
pub use crate::id_token::testing::Signer;
use crate::pkce::challenge;

/// What the stub answers.
#[derive(Debug, Clone)]
pub struct Script {
    pub subject: String,
    pub name: Option<String>,
    pub email: Option<String>,
    /// The client id that a first sign-in is issued.
    pub issued_client: String,
    pub access_token: String,
    pub refresh_token: String,
    /// What the token endpoint says was granted.
    pub scope: String,
    /// What the callback says was granted, if anything.
    pub callback_scope: Option<String>,
    /// Claims of the id token to set; `null` removes one.
    pub claims: Value,
    /// The header of the id token instead of the usual one.
    pub header: Option<Value>,
    /// An answer of the token endpoint instead of the tokens: status and body.
    pub token_answer: Option<(u16, String)>,
    /// The token endpoint sends the client elsewhere.
    pub token_redirect: bool,
    /// The key set instead of the stub's own.
    pub keys: Option<Value>,
    /// How long the token endpoint waits before it answers.
    pub token_delay: Duration,
    /// What a code begins with, before its number.
    pub code_prefix: String,
    /// The token endpoint refuses, repeating the whole request in its error.
    pub echo_request: bool,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            subject: "user-stub-0001".to_owned(),
            name: Some("Stub Person".to_owned()),
            email: Some("person@example.invalid".to_owned()),
            issued_client: "oaiapp_stub0001".to_owned(),
            access_token: "stub-access-token".to_owned(),
            refresh_token: "stub-refresh-token".to_owned(),
            scope: SCOPES.join(" "),
            callback_scope: Some(SCOPES.join(" ")),
            claims: json!({}),
            header: None,
            token_answer: None,
            token_redirect: false,
            keys: None,
            token_delay: Duration::ZERO,
            code_prefix: "stub-code-".to_owned(),
            echo_request: false,
        }
    }
}

struct Grant {
    client_id: String,
    nonce: String,
    challenge: String,
    redirect_uri: String,
}

#[derive(Default)]
struct Shared {
    script: Script,
    codes: HashMap<String, Grant>,
    token_requests: usize,
    key_requests: usize,
    /// Every form that reached the token endpoint.
    forms: Vec<BTreeMap<String, String>>,
    /// Every id token that it gave out.
    id_tokens: Vec<String>,
    next_code: u64,
}

/// The stub, running until it is dropped.
pub struct Stub {
    address: SocketAddr,
    signer: Arc<Signer>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Stub {
    pub fn start(script: Script) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let address = listener.local_addr().expect("an address");
        let signer = Arc::new(Signer::new("stub-key-1"));
        let shared = Arc::new(Mutex::new(Shared {
            script,
            ..Shared::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (signer, shared, stop) =
                (Arc::clone(&signer), Arc::clone(&shared), Arc::clone(&stop));
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let (signer, shared) = (Arc::clone(&signer), Arc::clone(&shared));
                    thread::spawn(move || answer(stream, address, &signer, &shared));
                }
            })
        };
        Self {
            address,
            signer,
            shared,
            stop,
            thread: Some(thread),
        }
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints::stub(self.address)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn signer(&self) -> &Signer {
        &self.signer
    }

    pub fn script(&self, change: impl FnOnce(&mut Script)) {
        change(&mut lock(&self.shared).script);
    }

    pub fn token_requests(&self) -> usize {
        lock(&self.shared).token_requests
    }

    pub fn key_requests(&self) -> usize {
        lock(&self.shared).key_requests
    }

    /// The forms that reached the token endpoint.
    pub fn forms(&self) -> Vec<BTreeMap<String, String>> {
        lock(&self.shared).forms.clone()
    }

    /// The id tokens that the token endpoint gave out.
    pub fn id_tokens(&self) -> Vec<String> {
        lock(&self.shared).id_tokens.clone()
    }

    /// Play the user who says yes in the browser: check the authorize address
    /// as the server would, and give the path and query of the callback.
    pub fn approve(&self, address: &str) -> Result<Callback, String> {
        let query = self.authorize_query(address)?;
        let mut shared = lock(&self.shared);
        let registering = query["client_id"] == REGISTER_CLIENT;
        if registering != query.contains_key("agent_name_hint") {
            return Err("agent_name_hint goes with a first sign-in only".to_owned());
        }
        let client_id = match registering {
            true => shared.script.issued_client.clone(),
            false => query["client_id"].clone(),
        };
        shared.next_code += 1;
        let code = format!("{}{}", shared.script.code_prefix, shared.next_code);
        shared.codes.insert(
            code.clone(),
            Grant {
                client_id: client_id.clone(),
                nonce: query["nonce"].clone(),
                challenge: query["code_challenge"].clone(),
                redirect_uri: query["redirect_uri"].clone(),
            },
        );
        let mut back = url::form_urlencoded::Serializer::new(String::new());
        back.append_pair("code", &code)
            .append_pair("state", &query["state"]);
        if let Some(scope) = &shared.script.callback_scope {
            back.append_pair("scope", scope);
        }
        if registering {
            back.append_pair("client_id", &client_id);
        }
        Callback::new(&query["redirect_uri"], &back.finish())
    }

    /// Play the user who says no.
    pub fn deny(&self, address: &str) -> Result<Callback, String> {
        let query = self.authorize_query(address)?;
        let mut back = url::form_urlencoded::Serializer::new(String::new());
        back.append_pair("error", "access_denied")
            .append_pair("state", &query["state"]);
        Callback::new(&query["redirect_uri"], &back.finish())
    }

    fn authorize_query(&self, address: &str) -> Result<BTreeMap<String, String>, String> {
        let authorize = self.endpoints().authorize().to_owned();
        let Some(query) = address.strip_prefix(&format!("{authorize}?")) else {
            return Err("not the authorize address".to_owned());
        };
        let mut seen = BTreeMap::new();
        for (name, value) in url::form_urlencoded::parse(query.as_bytes()).into_owned() {
            if seen.insert(name.clone(), value).is_some() {
                return Err(format!("{name} twice"));
            }
        }
        let is = |name: &str, value: &str| seen.get(name).map(String::as_str) == Some(value);
        for (name, value) in [
            ("response_type", "code"),
            ("code_challenge_method", "S256"),
            ("resource", RESOURCE),
        ] {
            if !is(name, value) {
                return Err(format!("{name} is not {value}"));
            }
        }
        if !is("scope", &SCOPES.join(" ")) {
            return Err("other scopes".to_owned());
        }
        for name in [
            "state",
            "nonce",
            "code_challenge",
            "client_id",
            "redirect_uri",
        ] {
            if seen.get(name).is_none_or(String::is_empty) {
                return Err(format!("no {name}"));
            }
        }
        let host = seen.get("ext_agent_host_id").cloned().unwrap_or_default();
        if !host.starts_with("urn:uuid:") || host.len() != 45 {
            return Err("no host id".to_owned());
        }
        let redirect = &seen["redirect_uri"];
        let port = redirect
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix(CALLBACK_PATH))
            .and_then(|port| port.parse::<u16>().ok());
        if port.is_none() {
            return Err("the redirect address is not 127.0.0.1 with the callback path".to_owned());
        }
        Ok(seen)
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Where the browser goes back to: the port and the path with the query.
#[derive(Debug, Clone)]
pub struct Callback {
    pub port: u16,
    pub target: String,
}

impl Callback {
    fn new(redirect_uri: &str, query: &str) -> Result<Self, String> {
        let rest = redirect_uri
            .strip_prefix("http://127.0.0.1:")
            .ok_or("not 127.0.0.1")?;
        let (port, path) = rest.split_once('/').ok_or("no path")?;
        Ok(Self {
            port: port.parse().map_err(|_| "no port")?,
            target: format!("/{path}?{query}"),
        })
    }

    /// The request that a browser sends.
    pub fn request(&self) -> String {
        format!(
            "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUser-Agent: stub-browser\r\nAccept: text/html\r\n\r\n",
            self.target, self.port
        )
    }

    /// Send it as a browser would, and give the whole answer.
    pub fn send(&self) -> std::io::Result<Vec<u8>> {
        send_raw(self.port, self.request().as_bytes())
    }
}

/// Send bytes to the port on 127.0.0.1 and read the whole answer.
pub fn send_raw(port: u16, bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(bytes)?;
    let _ = stream.shutdown(Shutdown::Write);
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(answer)
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn answer(stream: TcpStream, address: SocketAddr, signer: &Signer, shared: &Mutex<Shared>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header == "\r\n" || header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let base = format!("/{STUB_MARK}");
    let (status, extra, text) = match line.split(' ').take(2).collect::<Vec<_>>()[..] {
        ["POST", path] if path == format!("{base}/token") => token(&body, address, signer, shared),
        ["GET", path] if path == format!("{base}/keys") => {
            let mut shared = lock(shared);
            shared.key_requests += 1;
            let keys = shared
                .script
                .keys
                .clone()
                .unwrap_or_else(|| signer.key_set());
            (200, String::new(), keys.to_string())
        }
        _ => (404, String::new(), String::new()),
    };
    let mut stream = reader.into_inner();
    let reason = match status {
        200 => "OK",
        302 => "Found",
        404 => "Not Found",
        _ => "Error",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{text}",
        text.len()
    );
}

fn token(
    body: &[u8],
    address: SocketAddr,
    signer: &Signer,
    shared: &Mutex<Shared>,
) -> (u16, String, String) {
    let form: BTreeMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
    let (script, grant) = {
        let mut shared = lock(shared);
        shared.token_requests += 1;
        shared.forms.push(form.clone());
        let grant = form.get("code").and_then(|code| shared.codes.remove(code));
        (shared.script.clone(), grant)
    };
    thread::sleep(script.token_delay);
    if script.token_redirect {
        return (
            302,
            "Location: http://127.0.0.1:9/elsewhere\r\n".to_owned(),
            String::new(),
        );
    }
    if let Some((status, body)) = script.token_answer {
        return (status, String::new(), body);
    }
    if script.echo_request {
        let repeated = String::from_utf8_lossy(body).into_owned();
        let body = json!({"error": repeated, "error_description": repeated, "error_uri": repeated});
        return (400, String::new(), body.to_string());
    }
    let invalid = (
        400,
        String::new(),
        json!({"error": "invalid_grant", "error_description": "the request repeated"}).to_string(),
    );
    let Some(grant) = grant else { return invalid };
    let fits = |name: &str, value: &str| form.get(name).map(String::as_str) == Some(value);
    let verifier_fits = form
        .get("code_verifier")
        .is_some_and(|verifier| challenge(verifier) == grant.challenge);
    if !fits("grant_type", "authorization_code")
        || !fits("client_id", &grant.client_id)
        || !fits("redirect_uri", &grant.redirect_uri)
        || !fits("resource", RESOURCE)
        || !verifier_fits
    {
        return invalid;
    }
    let now = id_token::now();
    let mut claims = json!({
        "iss": Endpoints::stub(address).issuer(),
        "aud": grant.client_id,
        "sub": script.subject,
        "nonce": grant.nonce,
        "iat": now,
        "exp": now + 3600,
    });
    if let Some(name) = &script.name {
        claims["name"] = json!(name);
    }
    if let Some(email) = &script.email {
        claims["email"] = json!(email);
    }
    if let Value::Object(changes) = &script.claims {
        for (name, value) in changes {
            match value {
                Value::Null => {
                    claims.as_object_mut().map(|it| it.remove(name));
                }
                value => claims[name] = value.clone(),
            }
        }
    }
    let header = script.header.clone().unwrap_or_else(|| signer.header());
    let id_token = signer.sign(&header, &claims);
    lock(shared).id_tokens.push(id_token.clone());
    let tokens = json!({
        "access_token": script.access_token,
        "refresh_token": script.refresh_token,
        "id_token": id_token,
        "token_type": "Bearer",
        "expires_in": 3600,
        "scope": script.scope,
    });
    (200, String::new(), tokens.to_string())
}
