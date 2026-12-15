//! The macOS Keychain.

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use sha2::{Digest, Sha256};

/// Where the installed app keeps its secrets.
pub const RELEASE_SERVICE: &str = "app.goober.secrets";

/// The Keychain service for this build and data directory.
///
/// Release builds use [`RELEASE_SERVICE`]. Development builds get a name that
/// belongs to their data directory, so they can never read or replace the
/// user's real keys. The directory has to exist, because its name is resolved
/// first: one directory must not have two services.
pub fn service_name(data_dir: &Path) -> io::Result<String> {
    if !cfg!(debug_assertions) {
        return Ok(RELEASE_SERVICE.to_owned());
    }
    development_service(data_dir)
}

fn development_service(data_dir: &Path) -> io::Result<String> {
    let path = data_dir.canonicalize()?;
    let digest = Sha256::digest(path.as_os_str().as_bytes());
    let short: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("app.goober.dev.{short}"))
}

#[cfg(target_os = "macos")]
pub use store::KeychainStore;

#[cfg(target_os = "macos")]
mod store {
    use security_framework::base::Error;
    use security_framework::item::{ItemClass, ItemSearchOptions};
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password, generic_password, set_generic_password,
    };

    use super::RELEASE_SERVICE;
    use crate::store::check_name;
    use crate::{Secret, SecretError, SecretStore};

    const NOT_FOUND: i32 = -25300;
    /// The user cancelled, the password was wrong, no question may be shown.
    const DENIED: [i32; 3] = [-128, -25293, -25308];

    /// Secrets as generic passwords in the user's login keychain.
    ///
    /// macOS decides who may read an entry by the program that made it, so a
    /// rebuilt program may make it ask the user.
    pub struct KeychainStore {
        service: String,
    }

    impl KeychainStore {
        /// `service` comes from [`service_name`](crate::service_name).
        /// Development builds refuse the name that the installed app uses.
        pub fn new(service: String) -> Result<Self, SecretError> {
            check_name(&service)?;
            if cfg!(debug_assertions) && service == RELEASE_SERVICE {
                return Err(SecretError::ServiceIsLive);
            }
            Ok(Self { service })
        }
    }

    fn error(err: Error) -> SecretError {
        match err.code() {
            code if DENIED.contains(&code) => SecretError::Denied(code),
            code => SecretError::Keychain(code),
        }
    }

    /// None when the answer was that there is no such entry.
    fn found<T>(answer: Result<T, Error>) -> Result<Option<T>, SecretError> {
        match answer {
            Ok(value) => Ok(Some(value)),
            Err(err) if err.code() == NOT_FOUND => Ok(None),
            Err(err) => Err(error(err)),
        }
    }

    impl SecretStore for KeychainStore {
        fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
            check_name(name)?;
            set_generic_password(&self.service, name, secret.expose().as_bytes()).map_err(error)
        }

        fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
            check_name(name)?;
            let entry = PasswordOptions::new_generic_password(&self.service, name);
            match found(generic_password(entry))? {
                None => Ok(None),
                Some(bytes) => Secret::from_bytes(bytes)
                    .map(Some)
                    .ok_or(SecretError::NotText),
            }
        }

        fn exists(&self, name: &str) -> Result<bool, SecretError> {
            check_name(name)?;
            // Asks for neither the value nor anything else about the entry, so
            // macOS has no reason to ask the user.
            let answer = ItemSearchOptions::new()
                .class(ItemClass::generic_password())
                .service(&self.service)
                .account(name)
                .search();
            Ok(found(answer)?.is_some())
        }

        fn delete(&self, name: &str) -> Result<bool, SecretError> {
            check_name(name)?;
            Ok(found(delete_generic_password(&self.service, name))?.is_some())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_dir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("goober.")
            .tempdir_in("/tmp")
            .expect("a temporary directory")
    }

    #[test]
    fn keychain_service_isolated() {
        let (one, two) = (data_dir(), data_dir());
        let name = development_service(one.path()).expect("exists");
        assert_ne!(name, RELEASE_SERVICE);
        assert!(name.starts_with("app.goober.dev."), "{name}");
        assert_eq!(name.len(), "app.goober.dev.".len() + 16);
        assert_ne!(name, development_service(two.path()).expect("exists"));
        // /tmp is a link to /private/tmp.
        let resolved = one.path().canonicalize().expect("exists");
        assert_ne!(resolved, one.path());
        assert_eq!(name, development_service(&resolved).expect("exists"));
        assert!(development_service(&one.path().join("missing")).is_err());

        let used = service_name(one.path()).expect("exists");
        if cfg!(debug_assertions) {
            assert_eq!(used, name);
        } else {
            assert_eq!(used, RELEASE_SERVICE);
        }
    }

    #[cfg(all(target_os = "macos", debug_assertions))]
    #[test]
    fn development_builds_refuse_the_real_service() {
        use crate::SecretError;
        let refused = KeychainStore::new(RELEASE_SERVICE.to_owned()).map(|_| ());
        assert_eq!(refused, Err(SecretError::ServiceIsLive));
    }

    /// Run by hand: macOS may show a question.
    /// `cargo test -p goober-secrets -- --ignored keychain`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses the login keychain and may show a prompt"]
    fn keychain_round_trip() {
        let dir = data_dir();
        let service = development_service(dir.path()).expect("exists");
        let store = KeychainStore::new(service).expect("a development service");
        crate::store::round_trip(&store, "example");
    }
}
