//! The macOS Keychain.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use nix::unistd::{Uid, User};
use sha2::{Digest, Sha256};

use crate::SecretError;

/// Where the user's real keys are.
pub const RELEASE_SERVICE: &str = "app.goober.secrets";

/// The Keychain service that belongs to a data directory.
///
/// [`RELEASE_SERVICE`] belongs to the live data directory and to no other.
/// Every other directory has a service of its own, in release builds too, so a
/// test, a benchmark or a soak run never meets the user's real keys.
///
/// The directory has to exist. Whether a missing one will be the live one
/// cannot be known for sure, and a guess would either touch real keys or store
/// them where the app does not look later. Development builds refuse the live
/// directory.
pub fn service_name(data_dir: &Path) -> Result<String, SecretError> {
    let live = goober_paths::live_data_dir(&account_home()?);
    service_for(data_dir, &live, cfg!(debug_assertions))
}

/// The home directory in the system's record of the user.
///
/// Not `$HOME`: a test that sets it to a temporary directory, and lets the data
/// directory follow from it, would otherwise be taken for the real app.
fn account_home() -> Result<PathBuf, SecretError> {
    User::from_uid(Uid::effective())
        .ok()
        .flatten()
        .map(|user| user.dir)
        .filter(|home| home.is_absolute())
        .ok_or(SecretError::LiveDirUnknown)
}

fn service_for(data_dir: &Path, live: &Path, development: bool) -> Result<String, SecretError> {
    let unusable = |err: std::io::Error| SecretError::DataDir(err.kind());
    if !is_same_directory(data_dir, live)? {
        let path = data_dir.canonicalize().map_err(unusable)?;
        let digest = Sha256::digest(path.as_os_str().as_bytes());
        let short: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        return Ok(format!("app.goober.dev.{short}"));
    }
    if development {
        return Err(SecretError::ServiceIsLive);
    }
    Ok(RELEASE_SERVICE.to_owned())
}

/// Compares the directories themselves and not their names. So a link, a
/// trailing slash, `..` and, on a drive that ignores it, case make no
/// difference, and nothing that only looks like the live directory passes.
fn is_same_directory(data_dir: &Path, live: &Path) -> Result<bool, SecretError> {
    let data = fs::metadata(data_dir).map_err(|err| SecretError::DataDir(err.kind()))?;
    if !data.is_dir() {
        return Err(SecretError::DataDir(ErrorKind::NotADirectory));
    }
    match fs::metadata(live) {
        Ok(live) => Ok((data.dev(), data.ino()) == (live.dev(), live.ino())),
        // `data_dir` exists, so it is not this one.
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(false)
        }
        Err(_) => Err(SecretError::LiveDirUnknown),
    }
}

#[cfg(target_os = "macos")]
pub use store::KeychainStore;

#[cfg(target_os = "macos")]
mod store {
    use std::path::Path;

    use security_framework::base::Error;
    use security_framework::item::{ItemClass, ItemSearchOptions};
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password, generic_password, set_generic_password,
    };

    use crate::store::check_name;
    use crate::{Remembering, Secret, SecretError, SecretStore, service_name};

    const NOT_FOUND: i32 = -25300;
    /// The user cancelled, the password was wrong, no question may be shown.
    const DENIED: [i32; 3] = [-128, -25293, -25308];

    /// Secrets as generic passwords in the user's login keychain.
    ///
    /// macOS decides who may read an entry by the program that made it, so a
    /// rebuilt program may make it ask the user. It can ask at every read, which
    /// is why nobody gets one of these without the memory in front of it.
    #[derive(Debug)]
    pub struct KeychainStore {
        service: String,
    }

    impl KeychainStore {
        /// The store that belongs to a data directory, which has to exist. See
        /// [`service_name`]. There is no way to choose a service by name.
        ///
        /// Does not use the Keychain yet. Each entry is read once, see
        /// [`Remembering`].
        pub fn open(data_dir: &Path) -> Result<Remembering<Self>, SecretError> {
            Ok(Remembering::new(Self::of(data_dir)?))
        }

        fn of(data_dir: &Path) -> Result<Self, SecretError> {
            Ok(Self {
                service: service_name(data_dir)?,
            })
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

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::RELEASE_SERVICE;

        /// Opening a store does not use the Keychain, so this is safe to run.
        #[test]
        fn a_temporary_directory_never_opens_the_real_service() {
            let dir = crate::keychain::tests::data_dir();
            let store = KeychainStore::of(dir.path()).expect("opens");
            assert_ne!(store.service, RELEASE_SERVICE);
            assert_eq!(Ok(store.service), service_name(dir.path()));
        }

        /// Run by hand: macOS may show a question.
        /// `cargo test -p goober-secrets -- --ignored keychain`
        #[test]
        #[ignore = "uses the login keychain and may show a prompt"]
        fn keychain_round_trip() {
            let dir = crate::keychain::tests::data_dir();
            let store = KeychainStore::of(dir.path()).expect("opens");
            assert_ne!(store.service, RELEASE_SERVICE);
            crate::store::round_trip(&store, "example");
            crate::store::round_trip(&Remembering::new(store), "example");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;

    use super::*;

    pub(super) fn data_dir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("goober.")
            .tempdir_in("/tmp")
            .expect("a temporary directory")
    }

    /// An invented live directory. Its name is the only thing it has in common
    /// with the real one, which no test looks at.
    fn invented_live(home: &Path) -> PathBuf {
        let live = goober_paths::live_data_dir(home);
        fs::create_dir_all(&live).expect("creates");
        live
    }

    fn own(name: &Result<String, SecretError>) -> bool {
        name.as_ref()
            .is_ok_and(|name| name.starts_with("app.goober.dev."))
    }

    #[test]
    fn keychain_service_isolated() {
        let (one, two) = (data_dir(), data_dir());
        let name = service_name(one.path()).expect("exists");
        assert_ne!(name, RELEASE_SERVICE, "in release builds too");
        assert!(name.starts_with("app.goober.dev."), "{name}");
        assert_eq!(name.len(), "app.goober.dev.".len() + 16);
        assert_ne!(name, service_name(two.path()).expect("exists"));
        // /tmp is a link to /private/tmp. One directory has one service.
        let resolved = one.path().canonicalize().expect("exists");
        assert_ne!(resolved, one.path());
        assert_eq!(name, service_name(&resolved).expect("exists"));
    }

    /// The other mistake: the app would not find the user's keys.
    #[test]
    fn the_live_directory_is_known_however_it_is_written() {
        let home = data_dir();
        let live = invented_live(home.path());
        fs::create_dir(live.join("run")).expect("creates");
        let link = home.path().join("link");
        symlink(&live, &link).expect("links");
        let linked_home = home.path().join("linked home");
        symlink(home.path(), &linked_home).expect("links");
        let text = live.to_str().expect("UTF-8").to_owned();

        let mut spellings = vec![
            live.clone(),
            live.canonicalize().expect("exists"),
            PathBuf::from(format!("{text}/")),
            PathBuf::from(format!("{text}//.")),
            live.join("run/.."),
            link,
            goober_paths::live_data_dir(&linked_home),
        ];
        // Whether case matters is up to the drive, so it is asked.
        let other_case = PathBuf::from(text.to_uppercase().replace("/TMP/", "/tmp/"));
        let shouted = home.path().with_file_name(
            home.path()
                .file_name()
                .expect("a name")
                .to_ascii_uppercase(),
        );
        if shouted.exists() {
            spellings.push(other_case);
        } else {
            let refused = service_for(&other_case, &live, false);
            assert_eq!(refused, Err(SecretError::DataDir(ErrorKind::NotFound)));
        }
        for spelling in &spellings {
            let name = service_for(spelling, &live, false);
            assert_eq!(name.as_deref(), Ok(RELEASE_SERVICE), "{spelling:?}");
            // And when it is the live path that is written that way.
            let name = service_for(&live, spelling, false);
            assert_eq!(name.as_deref(), Ok(RELEASE_SERVICE), "{spelling:?}");
            let refused = service_for(spelling, &live, true);
            assert_eq!(refused, Err(SecretError::ServiceIsLive), "{spelling:?}");
        }
    }

    /// The dangerous mistake: a test would touch real keys.
    #[test]
    fn nothing_else_is_the_live_directory() {
        let (home, other_home) = (data_dir(), data_dir());
        let live = invented_live(home.path());
        let parent = live.parent().expect("a parent");
        let sibling = parent.join("Goober-old");
        let inside = live.join("run");
        for dir in [&sibling, &inside] {
            fs::create_dir(dir).expect("creates");
        }
        let same_name = invented_live(other_home.path());
        let beside = live.join("../Goober-old");
        for dir in [
            parent,
            &sibling,
            &inside,
            &same_name,
            &beside,
            home.path(),
            Path::new("/"),
        ] {
            for development in [false, true] {
                let name = service_for(dir, &live, development);
                assert!(own(&name), "{dir:?}: {name:?}");
            }
        }
        // Before the app has ever run there is no live directory.
        fs::remove_dir_all(&live).expect("removes the invented one");
        assert!(own(&service_for(&sibling, &live, false)));
    }

    #[test]
    fn a_service_is_never_guessed() {
        let home = data_dir();
        let live = goober_paths::live_data_dir(home.path());
        let missing = Err(SecretError::DataDir(ErrorKind::NotFound));
        for development in [false, true] {
            // The live directory itself, before it has been created.
            assert_eq!(service_for(&live, &live, development), missing);
            let other = home.path().join("missing");
            assert_eq!(service_for(&other, &live, development), missing);
        }
        let file = home.path().join("file");
        fs::write(&file, "").expect("writes");
        assert_eq!(
            service_for(&file, &live, false),
            Err(SecretError::DataDir(ErrorKind::NotADirectory))
        );

        // The live directory may be there, but cannot be looked at.
        invented_live(home.path());
        let closed = home.path().join("Library");
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).expect("closes");
        let unknown = service_for(home.path(), &live, false);
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).expect("opens");
        assert_eq!(unknown, Err(SecretError::LiveDirUnknown));
    }

    const CHILD: &str = "GOOBER_TEST_SERVICE_OF";

    /// A process whose `$HOME` is a temporary directory keeps its data where the
    /// real app would under that home. That is not the user's live directory.
    #[test]
    fn a_borrowed_home_does_not_reach_the_real_service() {
        if let Some(dir) = std::env::var_os(CHILD) {
            let dir = PathBuf::from(dir);
            let home = std::env::var_os("HOME").expect("set below");
            assert_eq!(dir, goober_paths::live_data_dir(home.as_ref()));
            assert!(own(&service_name(&dir)));
            return;
        }
        let home = account_home().expect("is on record");
        assert!(home.is_absolute());
        let borrowed = data_dir();
        let live = invented_live(borrowed.path());
        let name = "keychain::tests::a_borrowed_home_does_not_reach_the_real_service";
        let child = Command::new(std::env::current_exe().expect("this test"))
            .args([name, "--exact"])
            .env("HOME", borrowed.path())
            .env(CHILD, &live)
            .output()
            .expect("runs");
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
    }
}
