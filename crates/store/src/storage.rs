use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustman_core::{HistoryEntry, Workspace};

use crate::sample::sample_workspace;

pub const HISTORY_LIMIT: usize = 200;

pub fn default_path() -> PathBuf {
    match directories::ProjectDirs::from("dev", "Rustman", "Rustman") {
        Some(dirs) => dirs.data_dir().join("workspace.json"),
        None => PathBuf::from("rustman-workspace.json"),
    }
}

pub fn load(path: &Path) -> (Workspace, Option<String>) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (sample_workspace(), None),
        Err(e) => {
            let warning = match back_up(path, "workspace") {
                Ok(backup) => format!(
                    "Could not read workspace: {e}. A copy was saved to {}",
                    backup.display()
                ),
                Err(_) => format!("Could not read workspace: {e}"),
            };
            return (sample_workspace(), Some(warning));
        }
    };
    match serde_json::from_slice::<Workspace>(&bytes) {
        Ok(ws) => (ws, None),
        Err(_) => {
            let warning = match back_up(path, "workspace") {
                Ok(backup) => format!(
                    "Workspace file was damaged and has been backed up to {}",
                    backup.display()
                ),
                Err(e) => format!("Workspace file was damaged and could not be backed up: {e}"),
            };
            (sample_workspace(), Some(warning))
        }
    }
}

pub fn history_path(workspace_path: &Path) -> PathBuf {
    workspace_path.with_file_name("history.json")
}

pub fn load_history(path: &Path) -> (Vec<HistoryEntry>, Option<String>) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (Vec::new(), None),
        Err(e) => {
            let warning = match back_up(path, "history") {
                Ok(backup) => format!(
                    "Could not read history: {e}. A copy was saved to {}",
                    backup.display()
                ),
                Err(_) => format!("Could not read history: {e}"),
            };
            return (Vec::new(), Some(warning));
        }
    };
    match serde_json::from_slice::<Vec<HistoryEntry>>(&bytes) {
        Ok(entries) => (entries, None),
        Err(_) => {
            let warning = match back_up(path, "history") {
                Ok(backup) => format!(
                    "History file was damaged and has been backed up to {}",
                    backup.display()
                ),
                Err(e) => format!("History file was damaged and could not be backed up: {e}"),
            };
            (Vec::new(), Some(warning))
        }
    }
}

pub fn save_history(path: &Path, entries: &[HistoryEntry]) -> Result<(), String> {
    let text =
        serde_json::to_string(entries).map_err(|e| format!("Could not save history: {e}"))?;
    write_atomic(path, &text, "Could not save history")
}

pub fn push_history(entries: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    entries.insert(0, entry);
    entries.truncate(HISTORY_LIMIT);
}

fn back_up(path: &Path, stem: &str) -> std::io::Result<PathBuf> {
    let backup = path.with_file_name(format!("{stem}.corrupt-{}.json", unix_secs()));
    fs::copy(path, &backup)?;
    Ok(backup)
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

pub fn save(path: &Path, ws: &Workspace) -> Result<(), String> {
    let text =
        serde_json::to_string_pretty(ws).map_err(|e| format!("Could not save workspace: {e}"))?;
    write_atomic(path, &text, "Could not save workspace")
}

fn write_atomic(path: &Path, text: &str, what: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{what}: {e}"))?;
    }
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    fs::write(&tmp, text).map_err(|e| format!("{what}: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("{what}: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustman-store-{}-{}", std::process::id(), name));
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("remove stale test directory");
        }
        dir
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = test_dir("save_then_load_roundtrip");
        let path = dir.join("workspace.json");
        let ws = sample_workspace();
        assert!(save(&path, &ws).is_ok());

        let (loaded, warning) = load(&path);
        assert_eq!(loaded, ws);
        assert!(warning.is_none());
        assert!(!dir.join("workspace.json.tmp").exists());
    }

    #[test]
    fn missing_file_loads_sample() {
        let path = test_dir("missing_file_loads_sample").join("nope.json");
        let (ws, warning) = load(&path);
        assert!(warning.is_none());
        assert_eq!(ws.collections.len(), 1);
        assert_eq!(ws.collections[0].name, "Sample API");
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = test_dir("corrupt_file_is_backed_up");
        fs::create_dir_all(&dir).expect("create test directory");
        let path = dir.join("workspace.json");
        fs::write(&path, "{not json").expect("write corrupt workspace");

        let (ws, warning) = load(&path);
        let message = warning.expect("warning for damaged file");
        assert!(message.contains("backed up"), "{message}");
        assert_eq!(ws.collections.len(), 1);
        assert_eq!(ws.collections[0].name, "Sample API");

        let backups = fs::read_dir(&dir)
            .expect("read test directory")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("workspace.corrupt-") && name.ends_with(".json")
            })
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn invalid_utf8_file_is_backed_up_not_overwritten() {
        let dir = test_dir("invalid_utf8_file_is_backed_up_not_overwritten");
        fs::create_dir_all(&dir).expect("create test directory");
        let path = dir.join("workspace.json");
        let bytes: [u8; 3] = [0xff, 0xfe, b'{'];
        fs::write(&path, bytes).expect("write invalid workspace");

        let (ws, warning) = load(&path);
        let message = warning.expect("warning for damaged file");
        assert!(message.contains("backed up"), "{message}");
        let expected = sample_workspace();
        let collection_names: Vec<&str> = ws.collections.iter().map(|c| c.name.as_str()).collect();
        let expected_collection_names: Vec<&str> = expected
            .collections
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(collection_names, expected_collection_names);
        let env_names: Vec<&str> = ws.environments.iter().map(|e| e.name.as_str()).collect();
        let expected_env_names: Vec<&str> = expected
            .environments
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(env_names, expected_env_names);

        let backups: Vec<PathBuf> = fs::read_dir(&dir)
            .expect("read test directory")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|p| {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
                name.is_some_and(|n| n.starts_with("workspace.corrupt-") && n.ends_with(".json"))
            })
            .collect();
        assert_eq!(backups.len(), 1);
        let backed_up = fs::read(&backups[0]).expect("read backup");
        assert_eq!(backed_up, bytes);
    }

    #[test]
    fn unreadable_path_is_not_replaced_silently() {
        let dir = test_dir("unreadable_path_is_not_replaced_silently");
        fs::create_dir_all(&dir).expect("create test directory");
        let (ws, warning) = load(&dir);
        let message = warning.expect("warning for unreadable file");
        assert!(
            message.starts_with("Could not read workspace: "),
            "{message}"
        );
        assert!(!message.contains("saved"), "{message}");
        assert_eq!(ws.collections.len(), 1);
    }

    #[test]
    fn save_creates_missing_parent_dirs() {
        let path = test_dir("save_creates_missing_parent_dirs")
            .join("a")
            .join("b")
            .join("workspace.json");
        assert!(save(&path, &sample_workspace()).is_ok());
        assert!(path.exists());
    }

    fn history_entry(name: &str) -> HistoryEntry {
        HistoryEntry {
            name: name.to_string(),
            url: format!("https://e.com/{name}"),
            status: Some(200),
            elapsed_ms: 12,
            size: 34,
            ..HistoryEntry::default()
        }
    }

    #[test]
    fn history_missing_file_loads_empty() {
        let path = test_dir("history_missing_file_loads_empty").join("history.json");
        let (entries, warning) = load_history(&path);
        assert!(entries.is_empty());
        assert!(warning.is_none());
    }

    #[test]
    fn history_corrupt_file_is_backed_up() {
        let dir = test_dir("history_corrupt_file_is_backed_up");
        fs::create_dir_all(&dir).expect("create test directory");
        let path = dir.join("history.json");
        fs::write(&path, "[{not json").expect("write corrupt history");

        let (entries, warning) = load_history(&path);
        let message = warning.expect("warning for damaged history");
        assert!(message.contains("backed up"), "{message}");
        assert!(entries.is_empty());

        let backups = fs::read_dir(&dir)
            .expect("read test directory")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("history.corrupt-") && name.ends_with(".json")
            })
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn history_roundtrip() {
        let dir = test_dir("history_roundtrip");
        let path = dir.join("history.json");
        let entries = vec![
            history_entry("first"),
            history_entry("second"),
            history_entry("third"),
        ];
        assert!(save_history(&path, &entries).is_ok());

        let (loaded, warning) = load_history(&path);
        assert_eq!(loaded, entries);
        assert!(warning.is_none());
        assert!(!dir.join("history.json.tmp").exists());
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
}
