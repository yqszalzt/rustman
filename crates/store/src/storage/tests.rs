use super::*;
use rustman_core::{Check, CheckKind, Cookie, KeyValue};
use std::cell::RefCell;
use std::collections::HashMap;
use tempfile::tempdir;

// No unit test talks to the user's real keyring.
#[derive(Default)]
struct TestStore(RefCell<HashMap<String, Vec<u8>>>);
impl KeyStore for TestStore {
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        self.0
            .borrow()
            .get(id)
            .cloned()
            .map(Zeroizing::new)
            .ok_or("no key".into())
    }
    fn set(&self, id: &str, secret: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().insert(id.into(), secret.into());
        Ok(())
    }
}

struct Unavailable;
impl KeyStore for Unavailable {
    fn get(&self, _: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        Err("keyring is locked".into())
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), String> {
        Err("keyring is locked".into())
    }
}

fn history_entry(name: &str) -> HistoryEntry {
    HistoryEntry {
        name: name.into(),
        url: format!("https://example.test/{name}?key=secret-in-url"),
        status: Some(200),
        elapsed_ms: 12,
        size: 34,
        ..HistoryEntry::default()
    }
}

fn private_data() -> (Workspace, Vec<HistoryEntry>) {
    let mut ws = sample_workspace();
    ws.cookies.push(Cookie {
        name: "session".into(),
        value: "secret-cookie".into(),
        ..Default::default()
    });
    ws.collections[0].auth.basic_password = "secret-password".into();
    ws.environments[0]
        .variables
        .push(KeyValue::new("token", "secret-variable"));
    let mut history = vec![history_entry("first"), history_entry("second")];
    history[0].request.auth.api_key_value = "secret-in-history".into();
    history[0]
        .request
        .headers
        .push(KeyValue::new("Authorization", "secret-header"));
    history[0].request.body.raw = "secret-body".into();
    history[0]
        .request
        .checks
        .push(Check::new(CheckKind::Latency));
    (ws, history)
}

fn assert_encrypted(path: &Path) {
    for file in [path.to_path_buf(), history_path(path)] {
        let text = fs::read_to_string(&file).unwrap();
        assert!(serde_json::from_str::<Envelope>(&text).is_ok());
        for hidden in [
            "secret-",
            "collections",
            "httpbin",
            "Authorization",
            "passwd",
            "secret-in-url",
        ] {
            assert!(!text.contains(hidden));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        }
    }
}

#[test]
fn legacy_app_cannot_overwrite_or_inject_into_the_new_vault() {
    let dir = tempdir().unwrap();
    let store = TestStore::default();
    let path = dir.path().join("workspace.vault.json");
    let legacy = dir.path().join("workspace.json");
    let old_history = dir.path().join("history.json");
    let (ws, history) = private_data();
    let raw = serde_json::to_vec(&ws).unwrap();
    fs::write(&legacy, &raw).unwrap();
    fs::write(&old_history, serde_json::to_vec(&history).unwrap()).unwrap();

    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Setup { existing: true, .. })
    ));
    assert_eq!(fs::read(&legacy).unwrap(), raw);
    assert!(!path.exists() && !history_path(&path).exists());
    open_with(&path, Unlock::System, &store).unwrap();
    assert_encrypted(&path);
    assert!(!legacy.exists() && !old_history.exists());
    let encrypted = fs::read(&path).unwrap();
    // A user could still have a shortcut pointing at 0.2.0.
    fs::write(&legacy, br#"{"collections":[]}"#).unwrap();
    fs::write(&old_history, b"[]").unwrap();
    let opened = open_with(&path, Unlock::Auto, &store).unwrap();
    assert_eq!(opened.workspace, ws);
    assert_eq!(opened.history, history);
    assert_eq!(fs::read(&path).unwrap(), encrypted);
    assert_eq!(fs::read(&legacy).unwrap(), br#"{"collections":[]}"#);
    assert_eq!(fs::read(&old_history).unwrap(), b"[]");
    assert!(write_export(&path, &legacy, b"response").is_err());
    assert!(write_export(&path, &old_history, b"response").is_err());
    assert_eq!(store.0.borrow().len(), 1);
}

#[test]
fn restart_between_encrypted_file_moves_recovers_both_files() {
    let dir = tempdir().unwrap();
    let store = TestStore::default();
    let path = dir.path().join("workspace.vault.json");
    let legacy = dir.path().join("workspace.json");
    let (ws, history) = private_data();
    let vault = Vault::system(&store, None).unwrap();
    vault.save(&legacy, &ws).unwrap();
    vault.save_history(&history_path(&path), &history).unwrap();
    let opened = open_with(&path, Unlock::Auto, &store).unwrap();
    assert_eq!(opened.workspace, ws);
    assert_eq!(opened.history, history);
    assert!(!legacy.exists());
    assert_encrypted(&path);
    assert_eq!(store.0.borrow().len(), 1);
}

#[test]
fn protected_history_is_never_paired_with_an_unrelated_plain_workspace() {
    let dir = tempdir().unwrap();
    let store = TestStore::default();
    let path = dir.path().join("workspace.vault.json");
    let protected_history = history_path(&path);
    let vault = Vault::system(&store, None).unwrap();
    vault.save_history(&protected_history, &[]).unwrap();
    let stored = fs::read(&protected_history).unwrap();
    for (name, data) in [
        ("workspace.json", r#"{"collections":[]}"#),
        ("history.json", "[]"),
        ("workspace.vault.json", r#"{"collections":[]}"#),
    ] {
        let file = dir.path().join(name);
        fs::write(&file, data).unwrap();
        assert!(matches!(
            open_with(&path, Unlock::Auto, &store),
            Err(OpenError::Blocked(_))
        ));
        assert_eq!(fs::read_to_string(&file).unwrap(), data);
        assert_eq!(fs::read(&protected_history).unwrap(), stored);
    }
}

#[test]
fn fresh_workspace_creates_parents_and_uses_one_persistent_key() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a/b/workspace.json");
    let store = TestStore::default();
    let result = open_with(&path, Unlock::Auto, &store).unwrap();
    assert_eq!(result.workspace.collections[0].name, "Sample API");
    assert!(result.history.is_empty());
    assert!(result.vault.protection() == Protection::System);
    let sample = result.workspace.clone();
    drop(result);
    let result = open_with(&path, Unlock::Auto, &store).unwrap();
    assert_eq!(result.workspace, sample);
    assert_eq!(store.0.borrow().len(), 1);
}

#[test]
fn encrypted_roundtrip_is_randomized_and_includes_all_sensitive_fields() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = TestStore::default();
    let (ws, history) = private_data();
    let opened = open_with(&path, Unlock::System, &store).unwrap();
    opened.vault.save(&path, &ws).unwrap();
    opened
        .vault
        .save_history(&history_path(&path), &history)
        .unwrap();
    let first = fs::read(&path).unwrap();
    opened.vault.save(&path, &ws).unwrap();
    assert_ne!(first, fs::read(&path).unwrap());
    assert_encrypted(&path);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3); // lock + two files
    drop(opened);
    let reloaded = open_with(&path, Unlock::Auto, &store).unwrap();
    assert_eq!(reloaded.workspace, ws);
    assert_eq!(reloaded.history, history);
}

#[test]
fn migrating_legacy_files_is_explicit_and_handles_interrupted_migration() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let h = history_path(&path);
    let (ws, history) = private_data();
    let original = serde_json::to_vec_pretty(&ws).unwrap();
    let raw_history = serde_json::to_vec(&history).unwrap();
    fs::write(&path, &original).unwrap();
    fs::write(&h, &raw_history).unwrap();
    let store = TestStore::default();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Setup { existing: true, .. })
    ));
    assert!(open_with(&path, Unlock::System, &Unavailable).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read(&h).unwrap(), raw_history);
    let opened = open_with(&path, Unlock::System, &store).unwrap();
    assert_encrypted(&path);
    assert_eq!(opened.workspace, ws);
    assert_eq!(opened.history, history);
    let sealed: Envelope = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        opened.vault.unseal(WORKSPACE, &sealed).unwrap().as_slice(),
        original
    );
    drop(opened);
    for (file, raw) in [(&h, &raw_history), (&path, &original)] {
        fs::write(file, raw).unwrap();
        let recovered = open_with(&path, Unlock::Auto, &store).unwrap();
        assert_eq!(recovered.workspace, ws);
        assert_eq!(recovered.history, history);
        assert_encrypted(&path);
        assert_eq!(store.0.borrow().len(), 1);
    }
}

#[test]
fn passphrase_roundtrip_when_system_keyring_is_unavailable() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    assert!(matches!(
        open_with(&path, Unlock::Auto, &Unavailable),
        Err(OpenError::Setup {
            existing: false,
            ..
        })
    ));
    assert!(open_with(&path, Unlock::Password("short"), &Unavailable).is_err());
    assert!(!path.exists());
    let password = "Длинная тестовая фраза";
    let opened = open_with(&path, Unlock::Password(password), &Unavailable).unwrap();
    let (ws, history) = private_data();
    opened.vault.save(&path, &ws).unwrap();
    opened
        .vault
        .save_history(&history_path(&path), &history)
        .unwrap();
    drop(opened);
    assert_encrypted(&path);
    let original = fs::read(&path).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &Unavailable),
        Err(OpenError::Password { failed: false })
    ));
    assert!(matches!(
        open_with(&path, Unlock::Password("wrong password"), &Unavailable),
        Err(OpenError::Password { failed: true })
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
    let loaded = open_with(&path, Unlock::Password(password), &Unavailable).unwrap();
    assert_eq!(loaded.workspace, ws);
    assert_eq!(loaded.history, history);
}

#[test]
fn missing_or_locked_key_does_not_replace_data_or_create_a_new_key() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    open_with(&path, Unlock::Auto, &TestStore::default()).unwrap();
    let original = fs::read(&path).unwrap();
    let empty = TestStore::default();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &Unavailable),
        Err(OpenError::Blocked(_))
    ));
    assert!(open_with(&path, Unlock::System, &empty).is_err());
    assert!(open_with(&path, Unlock::Password("other password"), &empty).is_err());
    assert!(empty.0.borrow().is_empty());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn swapping_files_or_modifying_ciphertext_fails_closed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = TestStore::default();
    open_with(&path, Unlock::Auto, &store).unwrap();
    let h = history_path(&path);
    fs::copy(&path, &h).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Blocked(_))
    ));
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut payload = json["payload"].as_str().unwrap().to_string();
    let replacement = if payload.starts_with('A') { "B" } else { "A" };
    payload.replace_range(0..1, replacement);
    json["payload"] = payload.into();
    fs::write(&h, b"[]").unwrap();
    let damaged = serde_json::to_vec(&json).unwrap();
    fs::write(&path, &damaged).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Blocked(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), damaged);
    assert_eq!(fs::read(&h).unwrap(), b"[]");
}

#[test]
fn corrupt_workspace_and_invalid_utf8_remain_intact() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    for bytes in [
        b"{not json".as_slice(),
        &[255, 254, 1],
        br#"{"rustman_vault":1}"#,
        br#"{"payload":"abc","collections":[]}"#,
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(matches!(
            open_with(&path, Unlock::System, &TestStore::default()),
            Err(OpenError::Blocked(_))
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn corrupt_history_preserves_original_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let workspace = serde_json::to_vec(&sample_workspace()).unwrap();
    fs::write(&path, &workspace).unwrap();
    fs::write(history_path(&path), b"[{not json").unwrap();
    assert!(open_with(&path, Unlock::System, &TestStore::default()).is_err());
    assert_eq!(fs::read(&path).unwrap(), workspace);
    assert_eq!(fs::read(history_path(&path)).unwrap(), b"[{not json");
}

#[test]
fn unreadable_path_is_not_replaced() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &TestStore::default()),
        Err(OpenError::Blocked(_))
    ));
    assert!(path.is_dir());
}

#[test]
fn concurrent_instance_cannot_overwrite_the_workspace() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = TestStore::default();
    let first = open_with(&path, Unlock::Auto, &store).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Blocked(_))
    ));
    drop(first);
    assert!(open_with(&path, Unlock::Auto, &store).is_ok());
}

#[test]
fn push_history_keeps_newest_limit() {
    let mut entries = Vec::new();
    for i in 0..205 {
        push_history(&mut entries, history_entry(&format!("entry-{i}")));
    }
    assert_eq!(entries.len(), 200);
    assert_eq!(entries[0].name, "entry-204");
    assert_eq!(entries[199].name, "entry-5");
}

#[test]
fn history_path_is_sibling_of_workspace() {
    let path = history_path(Path::new("/data/rustman/workspace.json"));
    assert_eq!(path, Path::new("/data/rustman/history.json"));
}

#[test]
fn export_guards_workspace_history_and_lock_even_before_the_first_request() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = TestStore::default();
    let _opened = open_with(&path, Unlock::Auto, &store).unwrap();
    let original = fs::read(&path).unwrap();
    for file in [
        path.clone(),
        history_path(&path),
        dir.path().join(".rustman.lock"),
    ] {
        assert!(write_export(&path, &file, b"plain").is_err());
    }
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        assert!(write_export(&path, &alias, b"plain").is_err());
        let hardlink = dir.path().join("linked");
        fs::hard_link(&path, &hardlink).unwrap();
        assert!(write_export(&path, &hardlink, b"plain").is_err());
    }
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!history_path(&path).exists());
    let export = dir.path().join("export.json");
    write_export(&path, &export, b"collection").unwrap();
    assert_eq!(fs::read(&export).unwrap(), b"collection");
}

#[test]
fn incompatible_version_or_history_from_another_vault_preserves_both_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let h = history_path(&path);
    let store = TestStore::default();
    open_with(&path, Unlock::Auto, &store).unwrap();
    let foreign = Vault::system(&store, None).unwrap();
    foreign
        .save_history(&h, &[history_entry("foreign")])
        .unwrap();
    let history = fs::read(&h).unwrap();
    let original = fs::read(&path).unwrap();
    assert!(matches!(
        open_with(&path, Unlock::Auto, &store),
        Err(OpenError::Blocked(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
    let mut envelope: Envelope = serde_json::from_slice(&original).unwrap();
    envelope.rustman_vault += 1;
    let newer = serde_json::to_vec(&envelope).unwrap();
    fs::write(&path, &newer).unwrap();
    assert!(
        matches!(open_with(&path,Unlock::System,&store),Err(OpenError::Blocked(message)) if message.contains("Unsupported"))
    );
    assert_eq!(fs::read(&path).unwrap(), newer);
    assert_eq!(fs::read(&h).unwrap(), history);
}

/// A 0.2.0 data directory: the new workspace path and the two plaintext files with their bytes.
struct OldData {
    dir: tempfile::TempDir,
    path: PathBuf,
    files: [(PathBuf, Vec<u8>); 2],
    ws: Workspace,
    history: Vec<HistoryEntry>,
}

fn old_data() -> OldData {
    let dir = tempdir().unwrap();
    let (ws, history) = private_data();
    let files = [
        (
            dir.path().join("workspace.json"),
            serde_json::to_vec_pretty(&ws).unwrap(),
        ),
        (
            dir.path().join("history.json"),
            serde_json::to_vec(&history).unwrap(),
        ),
    ];
    for (file, bytes) in &files {
        fs::write(file, bytes).unwrap();
    }
    OldData {
        path: dir.path().join("workspace.vault.json"),
        dir,
        files,
        ws,
        history,
    }
}

impl OldData {
    fn staged(&self) -> PathBuf {
        staged_history(&history_path(&self.path))
    }

    fn assert_untouched(&self) {
        for (file, bytes) in &self.files {
            assert_eq!(&fs::read(file).unwrap(), bytes, "{}", file.display());
        }
    }

    /// Opens the workspace and checks that all data arrived and no plaintext is left.
    fn assert_migrated(&self, unlock: Unlock<'_>, store: &TestStore) {
        let opened = open_with(&self.path, unlock, store).unwrap();
        assert_eq!(opened.workspace, self.ws);
        assert_eq!(opened.history, self.history);
        assert_encrypted(&self.path);
        let mut names: Vec<_> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ".rustman.lock",
                "history.vault.json",
                "workspace.vault.json"
            ]
        );
    }
}

#[test]
fn failed_migration_leaves_both_plain_files_for_the_old_version() {
    // Neither step before the commit may turn an old file into an envelope: 0.2.0 reads one as
    // an empty workspace and overwrites it.
    let old = old_data();
    let store = TestStore::default();
    // A directory in place of the staged file makes writing the history fail.
    fs::create_dir_all(old.staged().join("blocked")).unwrap();
    assert!(matches!(
        open_with(&old.path, Unlock::System, &store),
        Err(OpenError::Blocked(_))
    ));
    old.assert_untouched();
    assert!(!old.path.exists() && !history_path(&old.path).exists());
    fs::remove_dir_all(old.staged()).unwrap();
    old.assert_migrated(Unlock::System, &store);
}

#[test]
fn migration_stopped_before_the_commit_starts_again() {
    let old = old_data();
    let store = TestStore::default();
    // The previous attempt used its own key and only got as far as the staged history.
    let abandoned = Vault::system(&store, None).unwrap();
    abandoned
        .save_history(&old.staged(), &[history_entry("stale")])
        .unwrap();
    assert!(matches!(
        open_with(&old.path, Unlock::Auto, &store),
        Err(OpenError::Setup { existing: true, .. })
    ));
    old.assert_untouched();
    old.assert_migrated(Unlock::System, &store);
}

#[test]
fn migration_stopped_after_the_commit_is_finished() {
    for history_in_place in [false, true] {
        let old = old_data();
        let store = TestStore::default();
        let vault = Vault::system(&store, None).unwrap();
        let encrypted_history = if history_in_place {
            history_path(&old.path)
        } else {
            old.staged()
        };
        for (file, kind, bytes) in [
            (&encrypted_history, HISTORY, &old.files[1].1),
            (&old.path, WORKSPACE, &old.files[0].1),
        ] {
            vault
                .write(file, kind, Zeroizing::new(bytes.clone()), true)
                .unwrap();
        }
        old.assert_migrated(Unlock::Auto, &store);
        assert_eq!(store.0.borrow().len(), 1);
    }
}

#[test]
fn plain_files_changed_after_the_commit_are_kept() {
    let old = old_data();
    let store = TestStore::default();
    let vault = Vault::system(&store, None).unwrap();
    vault.save_history(&old.staged(), &old.history).unwrap();
    vault.save(&old.path, &old.ws).unwrap();
    // 0.2.0 ran before the migration was finished and saved something else.
    fs::write(&old.files[0].0, br#"{"collections":[]}"#).unwrap();
    let opened = open_with(&old.path, Unlock::Auto, &store).unwrap();
    assert_eq!(opened.workspace, old.ws);
    assert_eq!(opened.history, old.history);
    assert_eq!(fs::read(&old.files[0].0).unwrap(), br#"{"collections":[]}"#);
    assert!(!old.files[1].0.exists());
}

#[test]
fn unreadable_original_is_reported_and_removed_on_retry() {
    let old = old_data();
    let store = TestStore::default();
    let vault = Vault::system(&store, None).unwrap();
    for (file, kind, bytes) in [
        (history_path(&old.path), HISTORY, &old.files[1].1),
        (old.path.clone(), WORKSPACE, &old.files[0].1),
    ] {
        vault
            .write(&file, kind, Zeroizing::new(bytes.clone()), true)
            .unwrap();
    }
    // Reading a directory fails like a file locked by another program does.
    let (plain, bytes) = &old.files[0];
    fs::remove_file(plain).unwrap();
    fs::create_dir(plain).unwrap();
    assert!(matches!(
        open_with(&old.path, Unlock::Auto, &store),
        Err(OpenError::Blocked(message)) if message.contains("workspace.json")
    ));
    fs::remove_dir(plain).unwrap();
    fs::write(plain, bytes).unwrap();
    old.assert_migrated(Unlock::Auto, &store);
}

#[test]
fn staged_history_with_another_key_is_ignored() {
    let old = old_data();
    let store = TestStore::default();
    let vault = Vault::system(&store, None).unwrap();
    vault.save(&old.path, &old.ws).unwrap();
    let other = Vault::system(&store, None).unwrap();
    other
        .save_history(&old.staged(), &[history_entry("foreign")])
        .unwrap();
    let opened = open_with(&old.path, Unlock::Auto, &store).unwrap();
    assert_eq!(opened.workspace, old.ws);
    assert!(opened.history.is_empty());
    assert!(write_export(&old.path, &old.staged(), b"response").is_err());
}

#[test]
fn migrating_only_one_of_the_files_works() {
    for missing in [0, 1] {
        let old = old_data();
        let store = TestStore::default();
        fs::remove_file(&old.files[missing].0).unwrap();
        let opened = open_with(&old.path, Unlock::System, &store).unwrap();
        if missing == 0 {
            assert_eq!(opened.workspace.collections[0].name, "Sample API");
            assert_eq!(opened.history, old.history);
        } else {
            assert_eq!(opened.workspace, old.ws);
            assert!(opened.history.is_empty());
        }
        assert!(!old.files[0].0.exists() && !old.files[1].0.exists());
        assert!(old.path.exists() && !old.staged().exists());
    }
}
