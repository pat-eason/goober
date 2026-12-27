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
const NAMES: [&str; 21] = [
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

/// Settings that a program is started with, and most of them have a password in
/// them. A name that goes on after one of these, as `.envrc.work` does, is meant
/// too.
const ENVIRONMENTS: [&str; 4] = [".env", ".envrc", ".flaskenv", ".dev.vars"];

/// What stands between the parts of a name.
const BETWEEN: [char; 5] = ['.', '-', '_', '~', ' '];

/// An `.env.example` is there to be read.
const TO_READ: [&str; 5] = ["example", "sample", "template", "dist", "defaults"];

/// `vite.env.ts` is about an environment and is none.
const CODE: [&str; 18] = [
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "py", "rb", "go", "rs", "java", "kt",
    "swift", "php", "md", "snap",
];

/// What editors and people put behind a name when they keep a copy.
const COPIES: [&str; 6] = ["~", ".bak", ".old", ".orig", ".swp", ".save"];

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
    if path
        .split('/')
        .any(|it| FOLDERS.contains(&without_copy(it)))
    {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or_default();
    // Under both names, so that this only ever leaves out more.
    is_of_a_secret(name) || is_of_a_secret(without_copy(name))
}

/// The name that a file had before somebody's editor made a copy of it.
pub(crate) fn without_copy(mut name: &str) -> &str {
    loop {
        let before = name.len();
        name = name.strip_prefix(".#").unwrap_or(name);
        let between = name.strip_prefix('#').and_then(|it| it.strip_suffix('#'));
        name = between.unwrap_or(name);
        for copy in COPIES {
            name = name.strip_suffix(copy).unwrap_or(name);
        }
        if name.len() == before {
            return name;
        }
    }
}

/// Whether a file has the settings that a program is started with. One that is
/// there to be read counts too. The name is in small letters.
pub(crate) fn is_environment(name: &str) -> bool {
    let is_one = |rest: &str| rest.is_empty() || rest.starts_with(BETWEEN);
    if ENVIRONMENTS
        .iter()
        .filter_map(|it| name.strip_prefix(it))
        .any(is_one)
    {
        return true;
    }
    // `prod.env`, and `prod.env.local`.
    let ending = name.rsplit('.').next().unwrap_or_default();
    let is_inside = |(at, start): (usize, &str)| is_one(&name[at + start.len()..]);
    !CODE.contains(&ending) && name.match_indices(".env").any(is_inside)
}

/// The name without its last part, if that says that it is an example.
pub(crate) fn of_example(name: &str) -> Option<&str> {
    let (rest, last) = name.rsplit_once(BETWEEN).unwrap_or(("", name));
    TO_READ.contains(&last).then_some(rest)
}

fn is_of_a_secret(name: &str) -> bool {
    let after = |start: &str| name.strip_prefix(start);
    // `.env.example`, and `example.env`.
    let is_to_be_read = || of_example(name.strip_suffix(".env").unwrap_or(name)).is_some();
    NAMES.contains(&name)
        || ENDS.iter().any(|it| name.ends_with(it))
        || (is_environment(name) && !is_to_be_read())
        || SSH_KEYS.iter().filter_map(|it| after(it)).any(|rest| {
            // Copies too, such as `id_rsa.old`, but not the public half.
            rest.is_empty() || (rest.starts_with(BETWEEN) && !rest.ends_with(".pub"))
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

    fn copies_of(name: &str) -> Vec<String> {
        let mut copies: Vec<_> = COPIES.iter().map(|it| format!("{name}{it}")).collect();
        copies.extend([format!(".#{name}"), format!("#{name}#")]);
        copies.push(format!("{name}.orig.bak~"));
        copies
    }

    #[test]
    fn secret_name_list() {
        let mut kept: Vec<String> = NAMES.iter().map(|it| (*it).to_owned()).collect();
        kept.extend(ENDS.iter().map(|it| format!("prod{it}")));
        kept.extend(FOLDERS.iter().map(|it| format!("home/{it}/deep/config")));
        kept.extend(FOLDERS.iter().map(|it| (*it).to_owned()));
        for key in SSH_KEYS {
            let copies = ["", "_old", "-work", ".2", " copy"];
            kept.extend(copies.map(|it| format!("{key}{it}")));
        }
        kept.extend(CREDENTIALS.iter().map(|it| format!("credentials.{it}")));
        for name in ENVIRONMENTS {
            let more = [
                "",
                ".local",
                "-prod",
                "_test",
                "~",
                ".example.local",
                " copy",
            ];
            kept.extend(more.map(|it| format!("{name}{it}")));
        }
        kept.extend(
            [
                "credentials",
                "prod.env",
                "local.env",
                "secrets.env",
                "docker-compose.env",
                "prod.env.local",
                "prod.env.enc",
                "my.example.prod.env",
                "terraform.tfvars",
                "west.auto.tfvars",
                "service-account.json",
                "service-account-prod.json",
                "service_account_1.json",
                "client_secret_12.apps.json",
            ]
            .map(str::to_owned),
        );
        // Whatever is left out, a copy of it is too.
        let is_file = |it: &&String| !it.contains('/');
        let copies: Vec<_> = kept
            .iter()
            .filter(is_file)
            .flat_map(|it| copies_of(it))
            .collect();
        kept.extend(copies);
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
            ".env-example",
            ".env_sample",
            ".env.local.example",
            ".envrc.example",
            ".flaskenv.sample",
            ".dev.vars.example",
            "example.env",
            "docker.sample.env",
            "prod.env.example",
            "prod.tfvars.example",
            ".environment",
            ".envoy.yaml",
            "prod.environment",
            "vite.env.ts",
            "vite.env.d.ts",
            "vite-env.d.ts",
            "env.ts",
            "env",
            "env/prod.yaml",
            "dev.vars",
            "vars.tf",
            "notes.txt~",
            "main.rs.bak",
            "#readme.md#",
            ".#readme.md",
            "#",
            "~",
            ".bak",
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
