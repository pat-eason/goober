//! The files the store owns, and nothing else in the data directory.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::error::{Result, StoreError};

const DATABASE: &str = "goober.db";
/// The one copy taken before a migration. Anything whose name starts with this
/// is removed by a purge, so an unfinished copy is too.
const BACKUP: &str = "goober.db.bak";

pub(crate) struct Files {
    dir: PathBuf,
}

impl Files {
    /// Create the directory if needed and make it private if it is new.
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // SQLite is told to follow no links, and would refuse one anywhere in
        // the path.
        Ok(Self {
            dir: dir.canonicalize()?,
        })
    }

    pub(crate) fn database(&self) -> PathBuf {
        self.dir.join(DATABASE)
    }

    pub(crate) fn wal(&self) -> PathBuf {
        self.dir.join(format!("{DATABASE}-wal"))
    }

    fn shm(&self) -> PathBuf {
        self.dir.join(format!("{DATABASE}-shm"))
    }

    /// Where the copy from before the last migration is, if there is one.
    pub(crate) fn backup(&self) -> PathBuf {
        self.dir.join(BACKUP)
    }

    /// Make sure the database file exists and only its owner can open it.
    /// SQLite gives the files beside it the same mode.
    pub(crate) fn prepare_database(&self) -> Result<()> {
        match private_file(&self.database()) {
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                for file in [self.database(), self.wal(), self.shm()] {
                    match fs::set_permissions(&file, Permissions::from_mode(0o600)) {
                        Err(err) if err.kind() == ErrorKind::NotFound => {}
                        done => done?,
                    }
                }
                Ok(())
            }
            done => Ok(done.map(drop)?),
        }
    }

    /// Whether the last engine stopped without closing the database: closing
    /// it removes the log.
    pub(crate) fn was_left_open(&self) -> bool {
        self.wal().exists()
    }

    /// Wait until the drive has the write-ahead log.
    ///
    /// Opening and closing a database file would drop SQLite's locks on it,
    /// because POSIX locks belong to the process. The log is the one file that
    /// SQLite never locks.
    pub(crate) fn flush_wal(&self) -> Result<()> {
        match File::open(self.wal()) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
            Ok(wal) => Ok(wal.sync_all()?),
        }
    }

    pub(crate) fn wal_is_empty(&self) -> Result<bool> {
        match fs::metadata(self.wal()) {
            Ok(data) => Ok(data.len() == 0),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(true),
            Err(err) => Err(err.into()),
        }
    }

    /// Copy the open database to the backup file, replacing an older copy.
    pub(crate) fn back_up(&self, db: &Connection) -> Result<()> {
        self.remove_backups()?;
        let unfinished = self.dir.join(format!("{BACKUP}.tmp"));
        drop(private_file(&unfinished)?);
        let name = unfinished
            .to_str()
            .ok_or_else(|| StoreError::invalid("the data directory's path is not UTF-8"))?;
        db.execute("VACUUM INTO ?1", [name])?;
        File::open(&unfinished)?.sync_all()?;
        fs::rename(&unfinished, self.backup())?;
        self.flush_dir()
    }

    /// Remove the backup and anything an interrupted backup left.
    pub(crate) fn remove_backups(&self) -> Result<()> {
        let mut removed = false;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.file_name().as_bytes().starts_with(BACKUP.as_bytes()) {
                fs::remove_file(entry.path())?;
                removed = true;
            }
        }
        if removed {
            self.flush_dir()?;
        }
        Ok(())
    }

    fn flush_dir(&self) -> Result<()> {
        Ok(File::open(&self.dir)?.sync_all()?)
    }

    /// A connection that looks at the database without changing any file of it.
    /// None when there is no database yet.
    pub(crate) fn inspect(&self) -> Result<Option<Connection>> {
        match fs::metadata(self.database()) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
            Ok(data) if data.len() == 0 => return Ok(None),
            Ok(_) => {}
        }
        if !self.wal_is_empty()? {
            // Part of the database is in the log, so it has to be read too.
            return Ok(Some(Connection::open_with_flags(
                self.database(),
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?));
        }
        // "immutable" keeps SQLite from creating the log's files.
        let mut uri = OsString::from("file:");
        for byte in self.database().as_os_str().as_bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => {
                    uri.push((*byte as char).to_string());
                }
                other => uri.push(format!("%{other:02X}")),
            }
        }
        uri.push("?immutable=1");
        Ok(Some(Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_URI,
        )?))
    }
}

/// Create a file that only its owner can open. Fails when it exists.
fn private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}
