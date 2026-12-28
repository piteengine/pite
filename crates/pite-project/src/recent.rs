// SPDX-License-Identifier: MIT OR Apache-2.0
//! Persists per-user recent and pinned project entries outside repositories.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{ProjectError, Result};
use crate::trust::{config_dir, normalize_workspace_path};

pub const PROJECTS_STORE_FILE: &str = "projects.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProjects {
    #[serde(default)]
    pub projects: Vec<RecentProject>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProject {
    pub path: String,
    /// Whole Unix seconds when the project was last opened or launched.
    #[serde(default)]
    pub last_opened: u64,
    #[serde(default)]
    pub pinned: bool,
}

impl RecentProjects {
    /// Returns entries ordered pinned-first, then most recently opened, then by path.
    pub fn sorted(&self) -> Vec<&RecentProject> {
        let mut out: Vec<&RecentProject> = self.projects.iter().collect();
        out.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.last_opened.cmp(&a.last_opened))
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }
}

pub fn projects_store_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(PROJECTS_STORE_FILE))
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Missing files yield an empty registry.
pub fn load_recent_projects_from(store_path: &Path) -> Result<RecentProjects> {
    match crate::load_toml_fs(store_path) {
        Ok(store) => Ok(store),
        Err(ProjectError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Ok(RecentProjects::default())
        }
        Err(err) => Err(err),
    }
}

pub fn save_recent_projects_to(store_path: &Path, store: &RecentProjects) -> Result<()> {
    crate::save_toml(store_path, store)
}

/// Deduplicates by normalized path and preserves an existing entry's `pinned` state.
pub fn record_project_open_in(store_path: &Path, project_dir: &Path, now_secs: u64) -> Result<()> {
    let mut store = load_recent_projects_from(store_path)?;
    let key = normalize_workspace_path(project_dir);
    if let Some(entry) = store
        .projects
        .iter_mut()
        .find(|e| crate::strip_verbatim_prefix(&e.path) == key)
    {
        entry.path = key;
        entry.last_opened = now_secs;
    } else {
        store.projects.push(RecentProject {
            path: key,
            last_opened: now_secs,
            pinned: false,
        });
    }
    save_recent_projects_to(store_path, &store)
}

/// Inserts discovered projects not already tracked without modifying existing entries.
pub fn register_projects_in(store_path: &Path, project_dirs: &[PathBuf]) -> Result<usize> {
    let mut store = load_recent_projects_from(store_path)?;
    let mut added = 0;
    for dir in project_dirs {
        let key = normalize_workspace_path(dir);
        if !store
            .projects
            .iter()
            .any(|e| crate::strip_verbatim_prefix(&e.path) == key)
        {
            store.projects.push(RecentProject {
                path: key,
                last_opened: 0,
                pinned: false,
            });
            added += 1;
        }
    }
    if added > 0 {
        save_recent_projects_to(store_path, &store)?;
    }
    Ok(added)
}

pub fn scan_projects_in(root: &Path, max_depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    scan_dir(root, 0, max_depth, &mut found);
    found.sort();
    found
}

fn scan_dir(dir: &Path, depth: usize, max_depth: usize, found: &mut Vec<PathBuf>) {
    if dir.join(crate::MANIFEST_FILE).is_file() {
        found.push(dir.to_path_buf());
        return;
    }
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            || matches!(
                name.as_ref(),
                "target" | "node_modules" | "_cache" | "vendor"
            )
        {
            continue;
        }
        scan_dir(&path, depth + 1, max_depth, found);
    }
}

pub fn remove_project_in(store_path: &Path, project_dir: &Path) -> Result<bool> {
    let mut store = load_recent_projects_from(store_path)?;
    let key = normalize_workspace_path(project_dir);
    let before = store.projects.len();
    store
        .projects
        .retain(|e| crate::strip_verbatim_prefix(&e.path) != key);
    let removed = store.projects.len() != before;
    if removed {
        save_recent_projects_to(store_path, &store)?;
    }
    Ok(removed)
}

/// Returns `Ok(None)` when `project_dir` is not present in the registry.
pub fn toggle_project_pin_in(store_path: &Path, project_dir: &Path) -> Result<Option<bool>> {
    let mut store = load_recent_projects_from(store_path)?;
    let key = normalize_workspace_path(project_dir);
    let Some(entry) = store
        .projects
        .iter_mut()
        .find(|e| crate::strip_verbatim_prefix(&e.path) == key)
    else {
        return Ok(None);
    };
    entry.path = key;
    entry.pinned = !entry.pinned;
    let new_state = entry.pinned;
    save_recent_projects_to(store_path, &store)?;
    Ok(Some(new_state))
}

fn require_store_path() -> Result<PathBuf> {
    projects_store_path().ok_or_else(|| ProjectError::Io {
        path: PathBuf::from(PROJECTS_STORE_FILE),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "cannot resolve user config directory for recent projects store",
        ),
    })
}

pub fn load_recent_projects() -> Result<RecentProjects> {
    load_recent_projects_from(&require_store_path()?)
}

pub fn record_project_open(project_dir: &Path) -> Result<()> {
    record_project_open_in(&require_store_path()?, project_dir, now_unix_secs())
}

pub fn register_projects(project_dirs: &[PathBuf]) -> Result<usize> {
    register_projects_in(&require_store_path()?, project_dirs)
}

pub fn remove_project(project_dir: &Path) -> Result<bool> {
    remove_project_in(&require_store_path()?, project_dir)
}

pub fn toggle_project_pin(project_dir: &Path) -> Result<Option<bool>> {
    toggle_project_pin_in(&require_store_path()?, project_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn tmpdir(tag: &str) -> PathBuf {
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("pite-recent-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_store_loads_empty() {
        let root = tmpdir("missing");
        let store = root.join(PROJECTS_STORE_FILE);
        assert!(load_recent_projects_from(&store)
            .unwrap()
            .projects
            .is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn record_dedup_pin_sort_and_remove() {
        let root = tmpdir("ops");
        let store = root.join(PROJECTS_STORE_FILE);
        let a = root.join("alpha");
        let b = root.join("beta");
        let c = root.join("gamma");
        for dir in [&a, &b, &c] {
            std::fs::create_dir_all(dir).unwrap();
        }

        record_project_open_in(&store, &a, 100).unwrap();
        record_project_open_in(&store, &b, 200).unwrap();
        record_project_open_in(&store, &c, 300).unwrap();
        assert_eq!(toggle_project_pin_in(&store, &a).unwrap(), Some(true));

        record_project_open_in(&store, &a.join("."), 150).unwrap();
        let loaded = load_recent_projects_from(&store).unwrap();
        assert_eq!(loaded.projects.len(), 3);

        let ordered: Vec<&str> = loaded
            .sorted()
            .iter()
            .map(|e| Path::new(&e.path).file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(ordered, vec!["alpha", "gamma", "beta"]);
        assert!(loaded.sorted()[0].pinned);
        assert_eq!(loaded.sorted()[0].last_opened, 150);

        assert!(remove_project_in(&store, &b).unwrap());
        assert!(!remove_project_in(&store, &b).unwrap());
        assert_eq!(load_recent_projects_from(&store).unwrap().projects.len(), 2);

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn corrupt_store_errors_loudly() {
        let root = tmpdir("corrupt");
        let store = root.join(PROJECTS_STORE_FILE);
        std::fs::write(&store, "projects = \"nope\"\n").unwrap();
        let err = load_recent_projects_from(&store).unwrap_err();
        assert!(err.to_string().contains("cannot parse"), "got {err:#}");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scan_finds_projects_and_skips_ignored_dirs() {
        let root = tmpdir("scan");
        let store = root.join(PROJECTS_STORE_FILE);
        let p1 = root.join("examples").join("game_a");
        let p2 = root.join("nested").join("game_b");
        let ignored = root.join("target").join("fake");
        for dir in [&p1, &p2, &ignored] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(crate::MANIFEST_FILE), "[project]\nname = \"x\"\n").unwrap();
        }
        let found = scan_projects_in(&root, 4);
        assert_eq!(found, vec![p1.clone(), p2.clone()]);

        assert_eq!(register_projects_in(&store, &found).unwrap(), 2);
        assert_eq!(register_projects_in(&store, &found).unwrap(), 0);
        let loaded = load_recent_projects_from(&store).unwrap();
        assert_eq!(loaded.projects.len(), 2);
        assert!(loaded.projects.iter().all(|e| !e.path.starts_with(r"\\?\")));

        std::fs::remove_dir_all(&root).ok();
    }
}
