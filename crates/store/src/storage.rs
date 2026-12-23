//! Read both files before changing either. An authenticated file is never silently
//! replaced by a sample workspace, even if the keyring is locked or the file is damaged.
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use rustman_core::{HistoryEntry, Workspace};
use serde::{de::DeserializeOwned, Serialize};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

use crate::sample::sample_workspace;
use crate::vault::{Envelope, KeyInfo, KeyStore, SystemStore};
pub use crate::vault::{Protection, Vault};

pub const HISTORY_LIMIT: usize = 200;

pub fn default_path() -> PathBuf {
    match directories::ProjectDirs::from("dev", "Rustman", "Rustman") {
        Some(dirs) => dirs.data_dir().join("workspace.vault.json"),
        None => PathBuf::from("rustman-workspace.vault.json"),
    }
}

// 0.2.0 deserializes an envelope as an empty workspace. Give the encrypted
// files their own names so launching an older binary cannot overwrite them.
fn legacy_path(path: &Path) -> Option<PathBuf> {
    match path.file_name()?.to_str()? {
        "workspace.vault.json" => Some(path.with_file_name("workspace.json")),
        "rustman-workspace.vault.json" => Some(path.with_file_name("rustman-workspace.json")),
        _ => None,
    }
}

pub fn history_path(workspace_path: &Path) -> PathBuf {
    workspace_path.with_file_name(if legacy_path(workspace_path).is_some() {
        "history.vault.json"
    } else {
        "history.json"
    })
}

/// Encrypted history of a migration that has not been committed yet. It only counts once the
/// workspace with the same key exists, so an abandoned attempt is never picked up.
fn staged_history(history: &Path) -> PathBuf {
    let mut name = history.as_os_str().to_owned();
    name.push(".new");
    name.into()
}

/// Explicit user exports contain plaintext. Never let a Save dialog accidentally
/// replace the active vault, its history or its lock with an HTTP response or collection.
pub fn write_export(workspace: &Path, destination: &Path, bytes: &[u8]) -> Result<(), String> {
    let resolved = |path: &Path| {
        path.canonicalize().unwrap_or_else(|_| {
            let dir = parent(path);
            dir.canonicalize()
                .unwrap_or_else(|_| dir.to_path_buf())
                .join(path.file_name().unwrap_or_default())
        })
    };
    let output = resolved(destination);
    let history = history_path(workspace);
    let lock = parent(workspace).join(".rustman.lock");
    let legacy = legacy_path(workspace);
    let old_history = legacy.as_deref().map(history_path);
    let staged = staged_history(&history);
    for reserved in [
        Some(workspace),
        Some(&history),
        Some(&staged),
        Some(&lock),
        legacy.as_deref(),
        old_history.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        let private = resolved(reserved);
        let same = output == private
            || (cfg!(any(windows, target_os = "macos"))
                && output.as_os_str().eq_ignore_ascii_case(private.as_os_str()));
        #[cfg(unix)]
        let same = same || {
            use std::os::unix::fs::MetadataExt;
            match (fs::metadata(destination), fs::metadata(reserved)) {
                (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
                _ => false,
            }
        };
        if same {
            return Err("Choose a different file. Rustman uses this one for local storage.".into());
        }
    }
    fs::write(destination, bytes).map_err(|e| format!("Could not save the file. {e}"))
}

pub fn push_history(entries: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    entries.insert(0, entry);
    entries.truncate(HISTORY_LIMIT);
}

pub struct Opened {
    pub workspace: Workspace,
    pub history: Vec<HistoryEntry>,
    pub vault: Vault,
    pub lock: File,
}

#[derive(Clone, Copy)]
pub enum Unlock<'a> {
    Auto,
    System,
    Password(&'a str),
}

#[derive(Debug)]
pub enum OpenError {
    Setup {
        existing: bool,
        error: Option<String>,
    },
    Password {
        failed: bool,
    },
    Blocked(String),
}

impl From<String> for OpenError {
    fn from(message: String) -> Self {
        Self::Blocked(message)
    }
}

type Plaintext = Zeroizing<Vec<u8>>;

enum Disk<T> {
    Missing,
    Legacy(T, Plaintext),
    Encrypted(Envelope),
}

const WORKSPACE: &str = "workspace";
const HISTORY: &str = "history";

impl<T: DeserializeOwned> Disk<T> {
    fn read(path: &Path, kind: &str) -> Result<Self, String> {
        let bytes = match fs::read(path) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::Missing),
            Err(e) => return Err(format!("Could not read {kind}. {e}")),
        };
        let invalid = || format!("Unrecognized or damaged {kind} file. Restore a copy and retry.");
        if let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes) {
            if envelope.rustman_vault != 1 {
                return Err(format!(
                    "Unsupported {kind} format. Open it with a compatible version of Rustman."
                ));
            }
            return Ok(Self::Encrypted(envelope));
        }
        // Workspace has serde defaults. Without this guard, a damaged envelope could
        // deserialize as an empty workspace and be overwritten on the next save.
        let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let known = match kind {
            WORKSPACE => {
                json.get("collections").is_some_and(|c| c.is_array())
                    && json.get("rustman_vault").is_none()
                    && json.get("payload").is_none()
            }
            HISTORY => json.is_array(),
            _ => false,
        };
        if !known {
            return Err(invalid());
        }
        Ok(Self::Legacy(
            serde_json::from_value(json).map_err(|_| invalid())?,
            bytes,
        ))
    }

    fn key(&self) -> Option<KeyInfo> {
        match self {
            Self::Encrypted(e) => Some(e.key),
            _ => None,
        }
    }

    /// The value and its exact stored bytes, unless the file is missing.
    fn decode(
        self,
        vault: &Vault,
        kind: &str,
        default: impl FnOnce() -> T,
    ) -> Result<(T, Option<Plaintext>), OpenError> {
        match self {
            Self::Missing => Ok((default(), None)),
            Self::Legacy(value, bytes) => Ok((value, Some(bytes))),
            Self::Encrypted(e) => {
                let bytes = vault
                    .unseal(kind, &e)
                    .map_err(|_| match vault.protection() {
                        Protection::Password => OpenError::Password { failed: true },
                        Protection::System => OpenError::Blocked(format!(
                            "The {kind} file or its system key has changed. Check both and retry."
                        )),
                    })?;
                let data = serde_json::from_slice(&bytes).map_err(|_| {
                    format!("Could not decode {kind}. The file was left unchanged.")
                })?;
                Ok((data, Some(bytes)))
            }
        }
    }
}

pub fn open(path: &Path, unlock: Unlock<'_>) -> Result<Opened, OpenError> {
    open_with(path, unlock, &SystemStore)
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Migrate only once. The encrypted workspace under its new name is the commit point.
/// A later downgrade can create new plain files which must never be merged back.
fn source_paths(path: &Path) -> Result<(PathBuf, PathBuf), String> {
    let active_history = history_path(path);
    let exists = |p: &Path| {
        p.try_exists()
            .map_err(|e| format!("Could not inspect storage. {e}"))
    };
    if let Some(old) = legacy_path(path) {
        if !exists(path)? {
            let old_history = history_path(&old);
            if exists(&active_history)? {
                if exists(&old_history)? {
                    return Err("Both old and encrypted history files exist without the matching workspace. Restore the matching files.".into());
                }
                return Ok((old, active_history));
            }
            if exists(&old)? || exists(&old_history)? {
                return Ok((old, old_history));
            }
        }
    }
    Ok((path.to_owned(), active_history))
}

/// Removes a plaintext original once the vault holds the same bytes. Anything else was written
/// by an older version after the migration and belongs to the user.
fn remove_migrated(old: &Path, stored: Option<&Plaintext>) -> Result<(), String> {
    let Some(stored) = stored else {
        return Ok(());
    };
    let current = match fs::read(old) {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        // After the next save the original could no longer be recognized and would stay forever.
        Err(e) => {
            return Err(format!(
                "Could not check the old file {}. Close programs that use it and retry. {e}",
                old.display()
            ))
        }
    };
    if *stored != current {
        return Ok(());
    }
    // Make the renames durable first. Not every file system supports this.
    #[cfg(unix)]
    let _ = File::open(parent(old)).and_then(|dir| dir.sync_all());
    fs::remove_file(old).map_err(|e| {
        format!(
            "Your data is encrypted, but the old unencrypted file could not be removed. \
             Delete {} and retry. {e}",
            old.display()
        )
    })
}

fn open_with(path: &Path, unlock: Unlock<'_>, store: &impl KeyStore) -> Result<Opened, OpenError> {
    let dir = parent(path);
    fs::create_dir_all(dir).map_err(|e| format!("Could not create workspace directory. {e}"))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".rustman.lock"))
        .map_err(|e| format!("Could not open workspace lock. {e}"))?;
    lock.try_lock().map_err(|e| {
        format!("Could not lock this workspace. Close any other Rustman window and retry. {e}")
    })?;
    let (ws_file, history_file) = source_paths(path)?;
    let ws = Disk::<Workspace>::read(&ws_file, WORKSPACE)?;
    let mut history = Disk::<Vec<HistoryEntry>>::read(&history_file, HISTORY)?;
    let target_history = history_path(path);
    let staged = staged_history(&target_history);
    // Migration stopped after its commit point, before the history got its final name.
    let mut finish_history = false;
    if legacy_path(path).is_some() && ws_file == path && matches!(history, Disk::Missing) {
        if let Disk::Encrypted(e) = Disk::<Vec<HistoryEntry>>::read(&staged, HISTORY)? {
            if ws.key() == Some(e.key) {
                history = Disk::Encrypted(e);
                finish_history = true;
            }
        }
    }
    if legacy_path(path).is_some() {
        if (ws_file == path && matches!(ws, Disk::Legacy(..)))
            || (history_file == target_history && matches!(history, Disk::Legacy(..)))
        {
            return Err(OpenError::Blocked(
                "Expected encrypted files. Restore the matching workspace and history.".into(),
            ));
        }
        if ws_file != path && history_file == target_history && ws.key().is_none() {
            return Err(OpenError::Blocked(
                "The matching encrypted workspace is missing. Restore it and retry.".into(),
            ));
        }
    }
    let existing = !matches!(ws, Disk::Missing) || !matches!(history, Disk::Missing);
    if let (Some(a), Some(b)) = (ws.key(), history.key()) {
        if a != b {
            return Err(OpenError::Blocked(
                "Workspace and history use different keys. Restore the matching files.".into(),
            ));
        }
    }
    // If migration was interrupted between atomic renames, the first encrypted
    // file determines the key for the other file.
    let key = ws.key().or_else(|| history.key());
    let setup = |error| OpenError::Setup { existing, error };
    let vault = match key {
        Some(info) if info.protection == Protection::Password => match unlock {
            Unlock::Password(password) => Vault::derive(info, password)?,
            _ => return Err(OpenError::Password { failed: false }),
        },
        Some(info) => Vault::system(store, Some(info)).map_err(|e| {
            format!("Unlock the system keyring on the original device, then retry. {e}")
        })?,
        None => match unlock {
            Unlock::Auto if existing => return Err(setup(None)),
            Unlock::Password(password) => Vault::password(password).map_err(|e| setup(Some(e)))?,
            Unlock::Auto | Unlock::System => Vault::system(store, None)
                .map_err(|e| setup(Some(format!("System keyring unavailable. {e}"))))?,
        },
    };

    let missing_workspace = matches!(ws, Disk::Missing);
    let missing_history = matches!(history, Disk::Missing);
    let plain_workspace = matches!(ws, Disk::Legacy(..));
    let plain_history = matches!(history, Disk::Legacy(..));
    let (workspace, ws_bytes) = ws.decode(&vault, WORKSPACE, sample_workspace)?;
    let (history, history_bytes) = history.decode(&vault, HISTORY, Vec::new)?;
    // Preserve the exact original bytes during migration, including unknown fields.
    // Authenticate both inputs before replacing either of them.
    let seal = |file: &Path, kind: &str, bytes: &Option<Plaintext>| match bytes {
        Some(bytes) => vault.write(file, kind, bytes.clone(), true),
        None => Ok(()),
    };
    let move_file = |source: &Path, dest: &Path| {
        fs::rename(source, dest).map_err(|e| format!("Could not move encrypted data. {e}"))
    };
    if ws_file != path && (plain_workspace || missing_workspace) {
        // The old files stay complete and readable for 0.2.0 until both encrypted copies are
        // on disk. Before the commit a restart begins again, after it a restart finishes.
        seal(&staged, HISTORY, &history_bytes)?;
        if missing_workspace {
            vault.save(path, &workspace)?;
        } else {
            seal(path, WORKSPACE, &ws_bytes)?;
        }
        if !missing_history {
            move_file(&staged, &target_history)?;
        }
    } else {
        if plain_workspace {
            seal(&ws_file, WORKSPACE, &ws_bytes)?;
        } else if missing_workspace {
            vault.save(&ws_file, &workspace)?;
        }
        if plain_history {
            seal(&history_file, HISTORY, &history_bytes)?;
        }
        if finish_history {
            move_file(&staged, &target_history)?;
        }
        // Builds before this one encrypted the old files in place and then renamed them.
        if history_file != target_history && !missing_history {
            move_file(&history_file, &target_history)?;
        }
        if ws_file != path {
            move_file(&ws_file, path)?;
        }
    }
    if let Some(old) = legacy_path(path) {
        remove_migrated(&old, ws_bytes.as_ref())?;
        remove_migrated(&history_path(&old), history_bytes.as_ref())?;
    }
    Ok(Opened {
        workspace,
        history,
        vault,
        lock,
    })
}

impl Vault {
    pub fn save(&self, path: &Path, ws: &Workspace) -> Result<(), String> {
        self.save_data(path, WORKSPACE, ws)
    }

    pub fn save_history(&self, path: &Path, history: &[HistoryEntry]) -> Result<(), String> {
        self.save_data(path, HISTORY, history)
    }

    fn save_data(
        &self,
        path: &Path,
        kind: &str,
        data: &(impl Serialize + ?Sized),
    ) -> Result<(), String> {
        let bytes =
            serde_json::to_vec(data).map_err(|e| format!("Could not encode {kind}. {e}"))?;
        self.write(path, kind, Zeroizing::new(bytes), false)
    }

    fn write(
        &self,
        path: &Path,
        kind: &str,
        mut bytes: Plaintext,
        verify: bool,
    ) -> Result<(), String> {
        let original = verify.then(|| bytes.clone());
        let sealed = self.seal(kind, &mut bytes)?;
        let error = |e| format!("Could not save {kind}. {e}");
        let dir = parent(path);
        fs::create_dir_all(dir).map_err(error)?;
        // NamedTempFile creates a unique owner-only file on Unix. Only encrypted
        // data ever reaches that file, even if writing or renaming it fails.
        let mut tmp = NamedTempFile::new_in(dir).map_err(error)?;
        let encoded = serde_json::to_vec(&sealed).map_err(|e| e.to_string())?;
        tmp.write_all(&encoded).map_err(error)?;
        tmp.as_file().sync_all().map_err(error)?;
        if let Some(original) = original {
            let saved = fs::read(tmp.path()).map_err(error)?;
            let envelope = serde_json::from_slice(&saved).map_err(|e| e.to_string())?;
            if self.unseal(kind, &envelope)? != original {
                return Err(format!(
                    "Could not verify encrypted {kind}. The original is unchanged."
                ));
            }
        }
        tmp.persist(path).map_err(|e| error(e.error))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
