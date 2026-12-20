//! Files that usually hold secrets. They are the user's own, so they can be
//! read; but whoever shows one should ask first, and none of it may go to an
//! agent by accident.

/// Whether a file is usually kept secret, going by its path. Capitals do not
/// matter, because a Mac's drive opens `.env` under the name `.ENV` as well.
pub fn may_hold_secrets(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut parts: Vec<_> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let starts = [".env", "id_", "credentials"];
    let ends = [".pem", ".key", ".p12", ".pfx"];
    starts.iter().any(|it| name.starts_with(it))
        || ends.iter().any(|it| name.ends_with(it))
        || [".npmrc", ".netrc", ".pypirc"].contains(&name)
        || parts.iter().any(|it| [".aws", ".ssh"].contains(it))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_hint_list() {
        for path in [
            ".env",
            ".ENV",
            ".env.local",
            "apps/web/.Env.Production",
            "server.pem",
            "deep/in/SERVER.KEY",
            "id_ed25519",
            "id_rsa",
            ".npmrc",
            ".netrc",
            ".pypirc",
            "cert.p12",
            "cert.pfx",
            "credentials.json",
            "credentials",
            ".aws/config",
            ".ssh/config",
            "home/.SSH/known_hosts",
            ".aws/sso/cache/x.json",
        ] {
            assert!(may_hold_secrets(path), "{path}");
        }
        for path in [
            "",
            "environment.ts",
            "env.ts",
            "src/env/index.ts",
            "keys.rs",
            "keyboard.key.md",
            "identity.rs",
            ".env/readme.md/x",
            "my-credentials.md",
            "aws/config",
            ".sshx/config",
        ] {
            assert!(!may_hold_secrets(path), "{path}");
        }
    }
}
