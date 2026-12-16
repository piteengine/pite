// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sandboxed `res://`, `user://`, and project-relative path validation and resolution.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PathError {
    #[error("path `{path}` must use a `res://` URI")]
    MissingScheme { path: String },

    #[error("path must not be empty")]
    EmptyPath,

    #[error("path `{path}` uses `res://` but no project root is known")]
    MissingProjectRoot { path: String },

    #[error("path `{path}` contains a null byte")]
    NullByte { path: String },

    #[error("path `{path}` must not start with a root or prefix")]
    AbsoluteOrPrefix { path: String },

    #[error("path `{path}` attempts directory traversal outside the root")]
    Traversal { path: String },

    #[error("path `{path}` must be a single file or directory name")]
    InvalidName { path: String },

    #[error("path `{path}` escapes root `{root}` via symlink `{resolved}`")]
    SymlinkEscape {
        path: String,
        root: PathBuf,
        resolved: PathBuf,
    },

    #[error("failed to inspect path `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn parse_res_uri(uri: &str) -> Result<PathBuf, PathError> {
    reject_null_byte(uri)?;
    let relative = uri
        .strip_prefix("res://")
        .ok_or_else(|| PathError::MissingScheme {
            path: uri.to_string(),
        })?;
    normalize_relative_components(relative, uri)
}

pub fn normalize_relative_path(relative: &str) -> Result<PathBuf, PathError> {
    reject_null_byte(relative)?;
    normalize_relative_components(relative, relative)
}

pub fn sanitize_dir_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn user_data_dir(game_name: &str) -> Result<PathBuf, PathError> {
    let dir_name = sanitize_dir_name(game_name).ok_or_else(|| PathError::InvalidName {
        path: game_name.to_string(),
    })?;
    Ok(platform_data_root().join("pite").join(dir_name))
}

pub fn resolve_user_path(user_data_root: &Path, user_path: &str) -> Result<PathBuf, PathError> {
    reject_null_byte(user_path)?;
    let stripped = user_path.strip_prefix("user://").unwrap_or(user_path);
    if stripped.is_empty() {
        return Ok(user_data_root.to_path_buf());
    }
    Ok(user_data_root.join(normalize_relative_path(stripped)?))
}

pub fn validate_entry_name(name: &str) -> Result<(), PathError> {
    reject_null_byte(name)?;
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || !is_single_normal_component(name)
    {
        return Err(PathError::InvalidName {
            path: name.to_string(),
        });
    }
    Ok(())
}

/// Resolves a `res://` URI strictly inside `project_root`, rejecting traversal and escaping symlinks.
pub fn resolve_res_uri(project_root: &Path, uri: &str) -> Result<PathBuf, PathError> {
    let relative = parse_res_uri(uri)?;
    let candidate = project_root.join(relative);
    ensure_contained(project_root, &candidate, uri)?;
    Ok(candidate)
}

pub fn path_to_res_uri(project_root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(project_root)
        .ok()
        .map(|rel| format!("res://{}", rel.to_string_lossy().replace('\\', "/")))
}

/// Resolves a `res://` URI or relative path inside `project_root` (or standalone when `None`).
pub fn resolve_project_ref(
    project_root: Option<&Path>,
    base_dir: &Path,
    reference: &str,
) -> Result<PathBuf, PathError> {
    reject_null_byte(reference)?;
    if reference.is_empty() {
        return Err(PathError::EmptyPath);
    }
    if reference.starts_with("res://") {
        let root = project_root.ok_or_else(|| PathError::MissingProjectRoot {
            path: reference.to_string(),
        })?;
        return resolve_res_uri(root, reference);
    }

    let path = Path::new(reference);
    match project_root {
        Some(root) => resolve_contained_relative(root, base_dir, path, reference),
        None if path.is_absolute() => Ok(path.to_path_buf()),
        None => Ok(base_dir.join(path)),
    }
}

/// Derive the convention normal-map path (`<stem>.normal.<ext>`) beside an image path.
/// Returns `None` if `image_path` has no stem/extension or is already a `.normal.*` file.
pub fn normal_map_candidate(image_path: &Path) -> Option<PathBuf> {
    let stem = image_path.file_stem()?.to_str()?;
    let ext = image_path.extension()?.to_str()?;
    if stem.ends_with(".normal") {
        return None;
    }
    Some(image_path.with_file_name(format!("{stem}.normal.{ext}")))
}

/// If `res_path` is a `<stem>.normal.<ext>` image path, return its base `<stem>.<ext>` path.
pub fn base_texture_for_normal(res_path: &str) -> Option<String> {
    let (prefix, ext) = res_path.rsplit_once('.')?;
    let base = prefix.strip_suffix(".normal")?;
    Some(format!("{base}.{ext}"))
}

fn reject_null_byte(path: &str) -> Result<(), PathError> {
    if path.contains('\0') {
        return Err(PathError::NullByte {
            path: path.to_string(),
        });
    }
    Ok(())
}

fn reject_empty_or_leading_sep(rel: &str, original: &str) -> Result<(), PathError> {
    if rel.is_empty() {
        return Err(PathError::EmptyPath);
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(PathError::AbsoluteOrPrefix {
            path: original.to_string(),
        });
    }
    Ok(())
}

fn normalize_relative_components(relative: &str, original: &str) -> Result<PathBuf, PathError> {
    reject_empty_or_leading_sep(relative, original)?;
    let mut normalized = PathBuf::new();
    for segment in relative.split(['/', '\\']) {
        push_normalized_segment(&mut normalized, segment, original)?;
    }
    if normalized.as_os_str().is_empty() {
        return Err(PathError::EmptyPath);
    }
    Ok(normalized)
}

fn push_normalized_segment(
    normalized: &mut PathBuf,
    segment: &str,
    original: &str,
) -> Result<(), PathError> {
    if segment.is_empty() || segment == "." {
        return Ok(());
    }
    if segment == ".." {
        return Err(PathError::Traversal {
            path: original.to_string(),
        });
    }
    for comp in Path::new(segment).components() {
        match comp {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(PathError::Traversal {
                    path: original.to_string(),
                });
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(PathError::AbsoluteOrPrefix {
                    path: original.to_string(),
                });
            }
        }
    }
    Ok(())
}

fn is_single_normal_component(name: &str) -> bool {
    let mut comps = Path::new(name).components();
    matches!(
        (comps.next(), comps.next()),
        (Some(Component::Normal(_)), None)
    )
}

#[cfg(target_os = "windows")]
fn platform_data_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(target_os = "macos")]
fn platform_data_root() -> PathBuf {
    std::env::var_os("HOME")
        .map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn platform_data_root() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg);
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".local").join("share"))
        .unwrap_or_else(std::env::temp_dir)
}

fn resolve_contained_relative(
    root: &Path,
    base_dir: &Path,
    rel: &Path,
    original: &str,
) -> Result<PathBuf, PathError> {
    if rel.is_absolute() || original.starts_with('/') || original.starts_with('\\') {
        return Err(PathError::AbsoluteOrPrefix {
            path: original.to_string(),
        });
    }
    let joined = base_dir.join(rel);
    let Some(norm_candidate) = lexically_normalize(&joined) else {
        return Err(PathError::Traversal {
            path: original.to_string(),
        });
    };
    let norm_root = lexically_normalize(root).unwrap_or_else(|| root.to_path_buf());
    if !norm_candidate.starts_with(&norm_root) {
        return Err(PathError::Traversal {
            path: original.to_string(),
        });
    }
    ensure_contained(root, &norm_candidate, original)?;
    Ok(norm_candidate)
}

fn lexically_normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    Some(out)
}

fn resolve_dangling_symlink(symlink: &Path) -> std::io::Result<PathBuf> {
    let target = std::fs::read_link(symlink)?;
    let joined = if target.is_absolute() {
        target
    } else {
        symlink
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(target)
    };
    Ok(lexically_normalize(&joined).unwrap_or(joined))
}

fn canonicalize_deepest_existing(candidate: &Path) -> std::io::Result<PathBuf> {
    let mut tail_parts: Vec<&OsStr> = Vec::new();
    let mut cur = candidate;
    let mut base = loop {
        if cur.exists() {
            break std::fs::canonicalize(cur)?;
        }
        if std::fs::symlink_metadata(cur)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            break resolve_dangling_symlink(cur)?;
        }
        let Some(name) = cur.file_name() else {
            break cur.to_path_buf();
        };
        tail_parts.push(name);
        match cur.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => cur = parent,
            _ => break PathBuf::from("."),
        }
    };
    for part in tail_parts.into_iter().rev() {
        base.push(part);
    }
    Ok(base)
}

fn ensure_contained(
    project_root: &Path,
    candidate: &Path,
    original: &str,
) -> Result<(), PathError> {
    if !project_root.exists() {
        return Ok(());
    }
    let root_canon = std::fs::canonicalize(project_root).map_err(|source| PathError::Io {
        path: project_root.to_path_buf(),
        source,
    })?;
    let resolved = canonicalize_deepest_existing(candidate).map_err(|source| PathError::Io {
        path: candidate.to_path_buf(),
        source,
    })?;
    if !resolved.starts_with(&root_canon) {
        return Err(PathError::SymlinkEscape {
            path: original.to_string(),
            root: root_canon,
            resolved,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn rejects_empty_missing_and_traversal_res_paths() {
        let dir = TempDir::new("reject");
        assert!(matches!(
            resolve_res_uri(&dir.0, "scenes/main.ptscn"),
            Err(PathError::MissingScheme { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://"),
            Err(PathError::EmptyPath)
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res:///etc/passwd"),
            Err(PathError::AbsoluteOrPrefix { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://\\etc\\passwd"),
            Err(PathError::AbsoluteOrPrefix { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://../secret.txt"),
            Err(PathError::Traversal { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://assets/../../secret.txt"),
            Err(PathError::Traversal { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://assets\\..\\..\\secret.txt"),
            Err(PathError::Traversal { .. })
        ));
        assert!(matches!(
            resolve_res_uri(&dir.0, "res://a\0b"),
            Err(PathError::NullByte { .. })
        ));
    }

    #[test]
    fn reject_null_byte_catches_embedded_nuls() {
        assert!(reject_null_byte("clean/path").is_ok());
        assert!(matches!(
            reject_null_byte("bad\0path"),
            Err(PathError::NullByte { .. })
        ));
    }

    #[test]
    fn resolves_valid_res_and_in_project_relative_refs() {
        let dir = TempDir::new("valid");
        let scenes_nested = dir.0.join("scenes").join("nested");
        std::fs::create_dir_all(&scenes_nested).unwrap();

        let p = resolve_res_uri(&dir.0, "res://scenes/main.ptscn").unwrap();
        assert_eq!(p, dir.0.join("scenes").join("main.ptscn"));
        assert_eq!(
            path_to_res_uri(&dir.0, &p).as_deref(),
            Some("res://scenes/main.ptscn")
        );

        let rel = resolve_project_ref(Some(&dir.0), &scenes_nested, "../sub.ptscn").unwrap();
        assert_eq!(rel, dir.0.join("scenes").join("sub.ptscn"));

        assert!(matches!(
            resolve_project_ref(Some(&dir.0), &scenes_nested, "../../../etc/passwd"),
            Err(PathError::Traversal { .. })
        ));
        assert!(matches!(
            resolve_project_ref(Some(&dir.0), &scenes_nested, "/etc/passwd"),
            Err(PathError::AbsoluteOrPrefix { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_project_root() {
        let root = TempDir::new("sym-root");
        let outside = TempDir::new("sym-out");
        std::fs::write(outside.0.join("secret.txt"), b"secret").unwrap();
        std::os::unix::fs::symlink(&outside.0, root.0.join("link")).unwrap();

        let err = resolve_res_uri(&root.0, "res://link/secret.txt").unwrap_err();
        assert!(
            matches!(err, PathError::SymlinkEscape { .. }),
            "expected SymlinkEscape, got {err:?}"
        );
    }

    #[test]
    fn validates_single_entry_names() {
        assert!(validate_entry_name("hero.png").is_ok());
        assert!(validate_entry_name("").is_err());
        assert!(validate_entry_name(".").is_err());
        assert!(validate_entry_name("..").is_err());
        assert!(validate_entry_name("../evil").is_err());
        assert!(validate_entry_name("a/b").is_err());
        assert!(validate_entry_name("a\\b").is_err());
        assert!(validate_entry_name("a\0b").is_err());
    }

    #[test]
    fn resolves_user_paths_and_rejects_traversal() {
        let root = PathBuf::from("/tmp/pite-user-test");
        assert_eq!(resolve_user_path(&root, "").unwrap(), root);
        assert_eq!(resolve_user_path(&root, "user://").unwrap(), root);
        assert_eq!(
            resolve_user_path(&root, "user://saves/slot1.json").unwrap(),
            root.join("saves").join("slot1.json")
        );
        assert_eq!(
            resolve_user_path(&root, "slot1.json").unwrap(),
            root.join("slot1.json")
        );
        assert!(resolve_user_path(&root, "../secret").is_err());
        assert!(resolve_user_path(&root, "user://../secret").is_err());
        assert!(resolve_user_path(&root, "/etc/passwd").is_err());
        assert!(resolve_user_path(&root, "a\0b").is_err());
        assert!(user_data_dir("My Game!").unwrap().ends_with("pite/My-Game"));
        assert!(matches!(
            user_data_dir("..."),
            Err(PathError::InvalidName { .. })
        ));
    }

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir =
                std::env::temp_dir().join(format!("pite-path-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
