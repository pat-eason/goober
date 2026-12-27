//! Files that usually hold secrets, going by their names.
//!
//! There are two lists. [`kept_from_agents`] is a wall: a file with such a name
//! goes to no agent, whatever is in it. So it is narrow, and has only names that
//! are made for secrets. [`may_hold_secrets`] is a hint for whoever shows a file
//! to its owner, who can still read it. It has everything of the first list and
//! more.
//!
//! What a file holds is looked at in [`keys`](crate::keys).

/// Whether a file is usually kept secret, going by its path. Capitals do not
/// matter, because a Mac's drive opens `.env` under the name `.ENV` as well.
pub fn may_hold_secrets(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut parts: Vec<_> = lower.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let starts = [".env", "id_", "credentials"];
    let ends = [".pem", ".key", ".p12", ".pfx"];
    starts.iter().any(|it| name.starts_with(it))
        || ends.iter().any(|it| name.ends_with(it))
        || [".npmrc", ".netrc", ".pypirc"].contains(&name)
        || parts.iter().any(|it| [".aws", ".ssh"].contains(it))
        || kept_from_agents(path)
}

/// Programs keep their sign-ins in these, and nothing else.
const NAMES: [&str; 23] = [
    ".env",
    ".envrc",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".pgpass",
    ".my.cnf",
    ".git-credentials",
    ".htpasswd",
    ".dockercfg",
    ".vault-token",
    ".boto",
    ".s3cfg",
    "kubeconfig",
    "master.key",
    "auth.json",
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "secrets.toml",
    ".claude.json",
];

/// Keys and stores of keys, and what holds the state of whole computers.
const ENDS: [&str; 15] = [
    ".pem",
    ".key",
    ".p8",
    ".p12",
    ".pfx",
    ".jks",
    ".keystore",
    ".kdbx",
    ".ppk",
    ".ovpn",
    ".mobileprovision",
    ".tfvars",
    ".tfvars.json",
    ".tfstate",
    ".tfstate.backup",
];

/// Everything in one of these, and the folder itself.
const FOLDERS: [&str; 7] = [
    ".ssh", ".aws", ".gnupg", ".kube", ".docker", ".azure", ".gcloud",
];

/// An `.env.example` is there to be read.
const ENV_TO_READ: [&str; 5] = ["example", "sample", "template", "dist", "defaults"];

const SSH_KEYS: [&str; 6] = [
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_ecdsa_sk",
    "id_ed25519_sk",
];

/// With another ending, `credentials` is most likely code about them.
const CREDENTIALS: [&str; 9] = [
    "json",
    "yml",
    "yaml",
    "ini",
    "toml",
    "csv",
    "xml",
    "txt",
    "properties",
];

/// These end with `.json`.
const JSON_KEYS: [&str; 3] = ["service-account", "service_account", "client_secret"];

/// Whether no agent gets this file or folder, going by its path. That has to be
/// the path that the drive has for it, because the drive takes many spellings
/// for one name. See [`Root::open_for_agents`](crate::Root::open_for_agents).
pub fn kept_from_agents(path: &str) -> bool {
    let path = path.to_lowercase();
    if path.split('/').any(|it| FOLDERS.contains(&it)) {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or_default();
    let after = |start: &str| name.strip_prefix(start);
    NAMES.contains(&name)
        || ENDS.iter().any(|it| name.ends_with(it))
        || after(".env.").is_some_and(|rest| {
            let last = rest.rsplit('.').next().unwrap_or_default();
            !ENV_TO_READ.contains(&last)
        })
        || SSH_KEYS.iter().filter_map(|it| after(it)).any(|rest| {
            // Copies too, such as `id_rsa.old`, but not the public half.
            rest.is_empty() || (rest.starts_with('.') && !rest.ends_with(".pub"))
        })
        || after("credentials").is_some_and(|rest| {
            let ending = rest.strip_prefix('.');
            rest.is_empty() || ending.is_some_and(|it| CREDENTIALS.contains(&it))
        })
        || (name.ends_with(".json") && JSON_KEYS.iter().any(|it| name.starts_with(it)))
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
            // Of the other list.
            ".git-credentials",
            "infra/prod.tfvars",
            ".kube/config",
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

    #[test]
    fn secret_name_list() {
        let mut kept: Vec<String> = NAMES.iter().map(|it| (*it).to_owned()).collect();
        kept.extend(ENDS.iter().map(|it| format!("prod{it}")));
        kept.extend(FOLDERS.iter().map(|it| format!("home/{it}/deep/config")));
        kept.extend(FOLDERS.iter().map(|it| (*it).to_owned()));
        for key in SSH_KEYS {
            kept.extend(["", ".old", ".pub.bak"].map(|it| format!("{key}{it}")));
        }
        kept.extend(CREDENTIALS.iter().map(|it| format!("credentials.{it}")));
        kept.extend(
            [
                "credentials",
                ".env.local",
                ".env.example.local",
                "service-account.json",
                "service-account-prod.json",
                "service_account_1.json",
                "client_secret_12.apps.json",
            ]
            .map(str::to_owned),
        );
        for name in kept {
            for path in [
                name.clone(),
                name.to_uppercase(),
                format!("apps/web/{name}"),
            ] {
                assert!(kept_from_agents(&path), "{path}");
                assert!(may_hold_secrets(&path), "{path}");
            }
        }

        for path in [
            "",
            "credentials.ts",
            "credentials/mod.rs",
            "credentials.json.md",
            ".env.example",
            ".env.sample",
            ".env.production.template",
            ".env.dist",
            ".env.defaults",
            ".environment",
            "env.ts",
            "id_token.rs",
            "id_rsa.pub",
            "ID_RSA.PUB",
            "id_ed25519.pub",
            "id_rsas",
            "service-account.ts",
            "client_secret.md",
            "secrets.rs",
            "secrets",
            "oauth.json",
            "secrets.jsonl",
            "monkey",
            "key",
            "keys/pem.rs",
            "docker/config.json",
            ".github/workflows/ci.yml",
            "main.tf",
        ] {
            assert!(!kept_from_agents(path), "{path}");
        }
    }
}
