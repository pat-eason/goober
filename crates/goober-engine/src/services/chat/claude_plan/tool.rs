//! Finding the program that answers for the plan, and asking it how it is signed in.
//!
//! It is found like `gh`, and by the same code: an absolute path without links, that
//! nobody else on this Mac can change. Beside that it has to be the program as its
//! maker has signed it. A script that starts it is something else, because it can
//! set a key or another address first. macOS checks the signature, which takes a
//! while, so it is done once for each file. The file that starts is always the one
//! that was checked: see [`Starter::start`].
//!
//! The user has signed in to it or not, and only it knows. Goober asks, and keeps
//! two things of the answer: what kind of sign-in it is, and what the plan is
//! called, if that is a name that Goober knows. The rest is dropped here.

use std::future::pending;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use goober_protocol::claude_plan::{PlanKind, PlanSignIn, PlanTool};
use goober_worktree::End;
use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::start::{NotStarted, Starter};
use super::{Setup, Signature};
use crate::login::Login;
use crate::services::pr_status::find::{NotSafe, Program, ask_shell};
use crate::services::project_workspace_runner::{Output, Run, StopWith};
use crate::spawn::{self, Environment};

const NAME: &str = "claude";

/// The one that all of this was made and tried with. What it is started with, and
/// what it answers, can be different in an older one.
pub(super) const OLDEST: Version = Version(2, 1, 358);

const ASK_VERSION: &[&str] = &["--version"];
const ASK_SIGN_IN: &[&str] = &["auth", "status"];

/// Part of macOS.
const CODESIGN: &str = "/usr/bin/codesign";

/// Signed with a certificate that Apple has given to the maker of the program.
const BY_ITS_MAKER: &str =
    r#"=anchor apple generic and certificate leaf[subject.OU] = "Q6L2SF6YDW""#;

/// Where installers put it.
pub(super) fn usual_folders() -> Vec<PathBuf> {
    vec![
        Login::current().home().join(".local/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ]
}

/// The three numbers of a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Version(u32, u32, u32);

impl Version {
    /// From what the program prints, such as `2.1.358 (Name)`.
    fn read(printed: &[u8]) -> Option<Self> {
        let word = str::from_utf8(printed).ok()?.split_whitespace().next()?;
        // What comes after a dash is a trial of that version.
        let number = word.split('-').next()?;
        let mut parts = number.split('.').map(|part| {
            let is_number = part.bytes().all(|it| it.is_ascii_digit());
            is_number.then(|| part.parse().ok()).flatten()
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A program that Goober starts.
#[derive(Debug, Clone)]
pub(super) struct Tool {
    /// Where it was found. Often a link, which leads to another file after an
    /// update.
    place: PathBuf,
    pub(super) program: Program,
    pub(super) version: Version,
}

/// Why there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unusable {
    /// Never `Ready`.
    pub(super) why: PlanTool,
    pub(super) version: Option<Version>,
}

impl From<PlanTool> for Unusable {
    fn from(why: PlanTool) -> Self {
        Self { why, version: None }
    }
}

/// What is known about the file that was looked at last.
#[derive(Default)]
pub(super) struct Desk {
    found: Option<Tool>,
    /// The signature of this one is right.
    signed: Option<Program>,
}

impl Desk {
    /// The program, as long as it is the one that was found last. After an update it
    /// is looked for again.
    pub(super) async fn tool(
        &mut self,
        setup: &Setup,
        starter: &Arc<Starter>,
    ) -> Result<Tool, Unusable> {
        if let Some(found) = self.found.take()
            && let Some(Ok(program)) = look(&found.place, setup.limits.version).await
            && program == found.program
        {
            return Ok(self.found.insert(found).clone());
        }
        let found = self.find(setup, starter).await?;
        Ok(self.found.insert(found).clone())
    }

    /// The first one that Goober can use. When there is none, the one that comes
    /// closest says why.
    async fn find(&mut self, setup: &Setup, starter: &Arc<Starter>) -> Result<Tool, Unusable> {
        let mut places = Vec::new();
        if setup.places.login {
            places.extend(ask_shell(NAME, setup.limits.shell).await);
        }
        places.extend(setup.places.folders.iter().map(|it| it.join(NAME)));
        let mut why = Unusable::from(PlanTool::Missing);
        let mut seen = Vec::new();
        for place in places {
            let checked = match look(&place, setup.limits.version).await {
                None => continue,
                Some(Ok(program)) if seen.contains(&program) => continue,
                Some(Ok(program)) => {
                    seen.push(program.clone());
                    self.check(place, program, setup, starter).await
                }
                Some(Err(why)) => Err(why.into()),
            };
            match checked {
                Ok(tool) => return Ok(tool),
                Err(other) if closeness(other.why) > closeness(why.why) => why = other,
                Err(_) => {}
            }
        }
        Err(why)
    }

    async fn check(
        &mut self,
        place: PathBuf,
        mut program: Program,
        setup: &Setup,
        starter: &Arc<Starter>,
    ) -> Result<Tool, Unusable> {
        // It can be just now that it is updated. Twice in a row it is something else.
        for _ in 0..2 {
            // Before it is started for the first time.
            if self.signed.as_ref() != Some(&program) {
                match is_signed(&program, setup).await {
                    Some(true) => self.signed = Some(program.clone()),
                    Some(false) => return Err(PlanTool::NotOriginal.into()),
                    None => return Err(PlanTool::Silent.into()),
                }
            }
            let asked = starter.ask(&program, ASK_VERSION, setup.limits.version);
            let version = match asked.await {
                Ok(Some((0, printed))) => Version::read(&printed),
                Ok(_) | Err(NotStarted::Failed) => None,
                Err(NotStarted::Changed) => match look(&place, setup.limits.version).await {
                    Some(Ok(other)) => {
                        program = other;
                        continue;
                    }
                    Some(Err(why)) => return Err(why.into()),
                    None => return Err(PlanTool::Missing.into()),
                },
            };
            return match version {
                Some(version) if version >= OLDEST => Ok(Tool {
                    place,
                    program,
                    version,
                }),
                Some(_) => Err(Unusable {
                    why: PlanTool::TooOld,
                    version,
                }),
                None => Err(PlanTool::Silent.into()),
            };
        }
        Err(PlanTool::NotSafe.into())
    }
}

fn closeness(why: PlanTool) -> u8 {
    match why {
        PlanTool::TooOld => 4,
        PlanTool::Silent => 3,
        PlanTool::NotOriginal => 2,
        PlanTool::NotSafe => 1,
        PlanTool::Missing | PlanTool::Ready => 0,
    }
}

/// None when there is nothing, or nothing that could be started. A drive on a
/// network that is gone never answers, and then it is the same.
async fn look(place: &Path, time: Duration) -> Option<Result<Program, PlanTool>> {
    let place = place.to_owned();
    let looking = spawn_blocking(move || Program::look_at_another(&place));
    let looked = timeout(time, looking).await.ok()?.ok()??;
    Some(looked.map_err(|NotSafe| PlanTool::NotSafe))
}

/// None when macOS did not say in time.
async fn is_signed(program: &Program, setup: &Setup) -> Option<bool> {
    match setup.signature {
        Signature::OfItsMaker => {}
        #[cfg(feature = "test-providers")]
        Signature::TakenForGranted => return Some(true),
    }
    let env = Environment::new().set("PATH", "/usr/bin:/bin").ok()?;
    let checking = Run {
        label: "the signature of the program of a plan",
        program: spawn::Program::new(CODESIGN, env)
            .args(["--verify", "--strict", "-R", BY_ITS_MAKER])
            .args([program.path()]),
        input: Vec::new(),
        output: Output::Keep { most: 16 * 1024 },
        time: setup.limits.signature,
        stop_with: StopWith::Terminate,
        stop: Box::pin(pending()),
    };
    match checking.to_its_end().await.ok()?.end {
        End::Exited(Some(code)) => Some(code == 0),
        _ => None,
    }
}

/// How it is signed in. `Err` when it is not the file any more that was looked at.
pub(super) async fn ask_sign_in(
    tool: &Tool,
    setup: &Setup,
    starter: &Arc<Starter>,
) -> Result<(PlanSignIn, Option<PlanKind>), NotStarted> {
    let asked = starter.ask(&tool.program, ASK_SIGN_IN, setup.limits.answer);
    // It ends with 1 when nobody is signed in, and says so as well.
    Ok(match asked.await? {
        Some((0 | 1, printed)) => read_sign_in(&printed),
        _ => (PlanSignIn::Unknown, None),
    })
}

/// Only what is certain is a plan. No text of the answer goes any further.
fn read_sign_in(printed: &[u8]) -> (PlanSignIn, Option<PlanKind>) {
    let Ok(said) = serde_json::from_slice::<Value>(printed) else {
        return (PlanSignIn::Unknown, None);
    };
    let text = |name| said.get(name).and_then(Value::as_str);
    let is_in = said.get("loggedIn").and_then(Value::as_bool);
    let sign_in = match (is_in, text("authMethod")) {
        (Some(false), _) => PlanSignIn::None,
        (Some(true), Some("claude.ai")) => {
            let has_key = text("apiKeySource").is_some_and(|it| it != "none");
            let is_elsewhere = text("apiProvider").is_some_and(|it| it != "firstParty");
            match (has_key, is_elsewhere) {
                (true, _) => PlanSignIn::Key,
                (_, true) => PlanSignIn::Other,
                _ => PlanSignIn::Plan,
            }
        }
        (Some(true), Some("api_key" | "api_key_helper")) => PlanSignIn::Key,
        (Some(true), Some("oauth_token" | "third_party")) => PlanSignIn::Other,
        _ => PlanSignIn::Unknown,
    };
    let plan = match sign_in {
        PlanSignIn::Plan => text("subscriptionType").and_then(PlanKind::named),
        _ => None,
    };
    (sign_in, plan)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn versions() {
        let read = |text: &str| Version::read(text.as_bytes());
        assert_eq!(read("2.1.358 (Name)\n"), Some(OLDEST));
        assert_eq!(read("3.0.0"), Some(Version(3, 0, 0)));
        assert_eq!(read("2.2.0-beta.1 (Name)"), Some(Version(2, 2, 0)));
        for bad in [
            "",
            "\n",
            "2.1",
            "2.1.3.4",
            "v2.1.3",
            "2.1.x",
            "2..3",
            "2.+1.3",
            "Name 2.1.358",
            "99999999999.1.1",
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
        assert_eq!(Version::read(b"\xff"), None);
        assert!(Version(2, 1, 1000) > OLDEST && Version(2, 2, 0) > OLDEST);
        assert!(Version(2, 1, 99) < OLDEST && Version(1, 9, 999) < OLDEST);
        assert_eq!(OLDEST.to_string(), "2.1.358");
    }

    #[test]
    fn what_a_sign_in_is() {
        let read = |said: Value| read_sign_in(said.to_string().as_bytes());
        let of = |method: &str| read(json!({"loggedIn": true, "authMethod": method}));
        let full = json!({
            "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "email": "canary@example.com", "orgName": "Canary", "subscriptionType": "max",
        });
        assert_eq!(read(full.clone()), (PlanSignIn::Plan, Some(PlanKind::Max)));
        assert_eq!(of("claude.ai"), (PlanSignIn::Plan, None));
        for (method, expected) in [
            ("api_key", PlanSignIn::Key),
            ("api_key_helper", PlanSignIn::Key),
            ("oauth_token", PlanSignIn::Other),
            ("third_party", PlanSignIn::Other),
            ("none", PlanSignIn::Unknown),
            ("something_new", PlanSignIn::Unknown),
        ] {
            assert_eq!(of(method), (expected, None), "{method}");
        }
        let mut with = full.clone();
        with["loggedIn"] = json!(false);
        assert_eq!(read(with), (PlanSignIn::None, None));
        let mut with = full.clone();
        with["apiKeySource"] = json!("ANTHROPIC_API_KEY");
        assert_eq!(read(with), (PlanSignIn::Key, None));
        let mut with = full.clone();
        with["apiProvider"] = json!("bedrock");
        assert_eq!(read(with), (PlanSignIn::Other, None));
        // One with a new name is a plan all the same.
        let mut with = full;
        with["subscriptionType"] = json!("mega");
        assert_eq!(read(with), (PlanSignIn::Plan, None));
        for bad in [json!({}), json!([]), json!({"loggedIn": "true"})] {
            assert_eq!(read(bad), (PlanSignIn::Unknown, None));
        }
        assert_eq!(read_sign_in(b"Signed in"), (PlanSignIn::Unknown, None));
    }

    /// Only an engine for tests can leave out the check: what does it is not even
    /// compiled into any other.
    #[test]
    fn no_way_around_the_signature() {
        for source in [include_str!("tool.rs"), include_str!("../claude_plan.rs")] {
            // A text that is put together does not find itself.
            let taken = ["TakenFor", "Granted"].concat();
            let lines: Vec<_> = source.lines().map(str::trim).collect();
            for at in (0..lines.len()).filter(|at| lines[*at].contains(&taken)) {
                assert_eq!(lines[at - 1], r#"#[cfg(feature = "test-providers")]"#);
            }
        }
        assert!(BY_ITS_MAKER.contains("Q6L2SF6YDW"));
    }

    /// The program of macOS that checks it, with files that are not signed by the
    /// maker: one of Apple's and a script.
    #[tokio::test]
    async fn only_its_maker_can_have_signed_it() {
        let setup = Setup::default();
        assert_eq!(setup.signature, Signature::OfItsMaker);
        let dir = tempfile::tempdir().expect("temporary directory");
        let script = dir.path().join(NAME);
        std::fs::write(&script, "#!/bin/sh\n").expect("writes");
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&script, mode).expect("sets the mode");
        for place in [Path::new("/bin/ls"), &script] {
            let program = Program::look_at_another(place).expect("is there");
            let program = program.expect("is safe");
            assert_eq!(is_signed(&program, &setup).await, Some(false));
        }
    }
}
