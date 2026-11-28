// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sprite-source rules (`texture` vs `atlas` + `frame`) and project-wide
//! atlas reference checks for `pite check`.
//!
//! Frame tables are parsed by `pite-render` (it owns UVs and batching); this
//! crate reuses that parser so a file can never be valid for the renderer and
//! invalid for the checker.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pite_render::atlas::{self, Atlas};

use crate::{AssetError, Result, SpriteSourceError};

/// Where a `Sprite2D` gets its pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpriteSource {
    /// No texture at all: the node draws nothing (today's behavior).
    Empty,
    Texture(String),
    Atlas {
        atlas: String,
        frame: String,
    },
}

/// `texture` and `atlas` are mutually exclusive, and `frame` is meaningless
/// without an atlas. Every violation is an error, never a silent preference.
pub fn resolve_sprite_source(
    texture: Option<&str>,
    atlas_ref: Option<&str>,
    frame: Option<&str>,
) -> Result<SpriteSource> {
    let texture = texture.filter(|s| !s.is_empty());
    let atlas_ref = atlas_ref.filter(|s| !s.is_empty());
    let frame = frame.filter(|s| !s.is_empty());
    match (texture, atlas_ref, frame) {
        (Some(_), Some(_), _) => Err(SpriteSourceError::TextureAndAtlasConflict.into()),
        (None, Some(_), None) => Err(SpriteSourceError::AtlasRequiresFrame.into()),
        (Some(_), None, Some(_)) => Err(SpriteSourceError::FrameRequiresAtlas.into()),
        (None, None, Some(_)) => Err(SpriteSourceError::FrameRequiresAtlas.into()),
        (Some(texture), None, None) => Ok(SpriteSource::Texture(texture.to_string())),
        (None, Some(atlas_ref), Some(frame)) => Ok(SpriteSource::Atlas {
            atlas: atlas_ref.to_string(),
            frame: frame.to_string(),
        }),
        (None, None, None) => Ok(SpriteSource::Empty),
    }
}

/// One scene node drawing a named frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasUse {
    pub scene: String,
    pub node: String,
    pub atlas: String,
    pub frame: String,
}

/// One scene node referencing a named animation in an atlas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationUse {
    pub scene: String,
    pub node: String,
    pub atlas: String,
    pub animation: String,
}

fn atlas_path(root: &Path, atlas_ref: &str) -> Result<PathBuf> {
    Ok(pite_core::resolve_project_ref(Some(root), root, atlas_ref)?)
}

/// Structured atlas validation finding returned by [`atlas_report_structured`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum AtlasIssue {
    InvalidFrame {
        scene: String,
        node: String,
        atlas: String,
        message: String,
    },
    InvalidAnimation {
        scene: String,
        node: String,
        atlas: String,
        message: String,
    },
    LoadFailed {
        scene: String,
        node: String,
        atlas: String,
        message: String,
    },
    UnusedFrame {
        atlas: String,
        frame: String,
    },
    UnusedAnimation {
        atlas: String,
        animation: String,
    },
}

impl std::fmt::Display for AtlasIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFrame {
                scene,
                node,
                message,
                ..
            }
            | Self::InvalidAnimation {
                scene,
                node,
                message,
                ..
            }
            | Self::LoadFailed {
                scene,
                node,
                message,
                ..
            } => write!(f, "scene {scene}: node {node:?} {message}"),
            Self::UnusedFrame { atlas, frame } => {
                write!(f, "atlas {atlas:?}: frame {frame:?} is never referenced")
            }
            Self::UnusedAnimation { atlas, animation } => {
                write!(
                    f,
                    "atlas {atlas:?}: animation {animation:?} is never referenced"
                )
            }
        }
    }
}

/// Check every atlas reference in the project, returning structured `(errors, warnings)`
/// sorted and deduplicated for deterministic output.
pub fn atlas_report_structured(
    root: &Path,
    uses: &[AtlasUse],
    anim_uses: &[AnimationUse],
) -> (Vec<AtlasIssue>, Vec<AtlasIssue>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut by_atlas: BTreeMap<&str, (Vec<&AtlasUse>, Vec<&AnimationUse>)> = BTreeMap::new();
    for use_ in uses {
        by_atlas
            .entry(use_.atlas.as_str())
            .or_default()
            .0
            .push(use_);
    }
    for anim_use in anim_uses {
        by_atlas
            .entry(anim_use.atlas.as_str())
            .or_default()
            .1
            .push(anim_use);
    }
    for (atlas_ref, (uses, anim_uses)) in by_atlas {
        let loaded = atlas_path(root, atlas_ref).and_then(|path| {
            atlas::load_atlas(&path).map_err(|source| AssetError::Atlas {
                context: format!("load atlas {}", path.display()),
                message: format!("{source:#}"),
            })
        });
        let mut referenced_frames: Vec<&str> = Vec::new();
        let mut referenced_anims: Vec<&str> = Vec::new();

        for use_ in &uses {
            match &loaded {
                Ok(atlas) => match atlas.frame(&use_.frame) {
                    Ok(_) => referenced_frames.push(use_.frame.as_str()),
                    Err(e) => errors.push(AtlasIssue::InvalidFrame {
                        scene: use_.scene.clone(),
                        node: use_.node.clone(),
                        atlas: use_.atlas.clone(),
                        message: e.to_string(),
                    }),
                },
                Err(e) => errors.push(AtlasIssue::LoadFailed {
                    scene: use_.scene.clone(),
                    node: use_.node.clone(),
                    atlas: use_.atlas.clone(),
                    message: e.to_string(),
                }),
            }
        }

        for anim_use in &anim_uses {
            match &loaded {
                Ok(atlas) => match atlas.animation(&anim_use.animation) {
                    Ok(anim) => {
                        referenced_anims.push(anim_use.animation.as_str());
                        for f in &anim.frames {
                            referenced_frames.push(f.as_str());
                        }
                    }
                    Err(e) => errors.push(AtlasIssue::InvalidAnimation {
                        scene: anim_use.scene.clone(),
                        node: anim_use.node.clone(),
                        atlas: anim_use.atlas.clone(),
                        message: e.to_string(),
                    }),
                },
                Err(e) => errors.push(AtlasIssue::LoadFailed {
                    scene: anim_use.scene.clone(),
                    node: anim_use.node.clone(),
                    atlas: anim_use.atlas.clone(),
                    message: e.to_string(),
                }),
            }
        }

        if let Ok(atlas) = &loaded {
            for name in atlas.names() {
                if !referenced_frames.contains(&name) {
                    warnings.push(AtlasIssue::UnusedFrame {
                        atlas: atlas_ref.to_string(),
                        frame: name.to_string(),
                    });
                }
            }
            for anim_name in atlas.animation_names() {
                if !referenced_anims.contains(&anim_name) {
                    warnings.push(AtlasIssue::UnusedAnimation {
                        atlas: atlas_ref.to_string(),
                        animation: anim_name.to_string(),
                    });
                }
            }
        }
    }
    errors.sort();
    errors.dedup();
    warnings.sort();
    warnings.dedup();
    (errors, warnings)
}

/// Check every atlas reference in the project: unknown frames and animations are
/// errors (naming the alternatives), unreferenced frames and animations are warnings.
/// Output is sorted so repeated runs report identically.
pub fn atlas_report(
    root: &Path,
    uses: &[AtlasUse],
    anim_uses: &[AnimationUse],
) -> (Vec<String>, Vec<String>) {
    let (errors, warnings) = atlas_report_structured(root, uses, anim_uses);
    (
        errors.into_iter().map(|i| i.to_string()).collect(),
        warnings.into_iter().map(|i| i.to_string()).collect(),
    )
}

/// The sheet an atlas sidecar describes, for callers that resolve paths.
pub fn sheet_path(root: &Path, atlas_ref: &str) -> Result<PathBuf> {
    Ok(atlas::sheet_for_sidecar(&atlas_path(root, atlas_ref)?))
}

/// Load and validate one atlas sidecar, naming the file on failure.
pub fn load_sidecar(root: &Path, atlas_ref: &str) -> Result<Atlas> {
    let path = atlas_path(root, atlas_ref)?;
    let text = pite_core::vfs::read_to_string(&path).map_err(|source| AssetError::Io {
        op: "read atlas",
        path: path.clone(),
        source,
    })?;
    atlas::parse_atlas(&text).map_err(|source| AssetError::Atlas {
        context: format!("cannot parse atlas {}", path.display()),
        message: format!("{source:#}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn project(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("pite-atlas-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("assets").join("sheet.ptatlas"),
            r#"format_version = 1
texture = "sheet.png"
size = [64, 32]

[frames.player]
x = 0
y = 0
w = 32
h = 32

[frames.enemy]
x = 32
y = 0
w = 32
h = 32
"#,
        )
        .unwrap();
        dir
    }

    #[test]
    fn texture_and_atlas_are_mutually_exclusive() {
        let err = resolve_sprite_source(
            Some("res://a.png"),
            Some("res://sheet.ptatlas"),
            Some("player"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("mutually exclusive"), "got: {err}");
    }

    #[test]
    fn frame_requires_an_atlas_and_atlas_requires_a_frame() {
        let err = resolve_sprite_source(None, Some("res://sheet.ptatlas"), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("requires a `frame`"), "got: {err}");
        let err = resolve_sprite_source(None, None, Some("player"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("requires an `atlas`"), "got: {err}");
    }

    #[test]
    fn plain_texture_still_resolves() {
        assert_eq!(
            resolve_sprite_source(Some("res://a.png"), None, None).unwrap(),
            SpriteSource::Texture("res://a.png".to_string())
        );
        assert_eq!(
            resolve_sprite_source(Some("res://a.png"), Some(""), Some("")).unwrap(),
            SpriteSource::Texture("res://a.png".to_string())
        );
        assert_eq!(
            resolve_sprite_source(None, None, None).unwrap(),
            SpriteSource::Empty
        );
        assert_eq!(
            resolve_sprite_source(Some(""), Some(""), Some("")).unwrap(),
            SpriteSource::Empty
        );
        assert_eq!(
            resolve_sprite_source(None, Some("res://sheet.ptatlas"), Some("player")).unwrap(),
            SpriteSource::Atlas {
                atlas: "res://sheet.ptatlas".to_string(),
                frame: "player".to_string()
            }
        );
        assert_eq!(
            resolve_sprite_source(Some(""), Some("res://sheet.ptatlas"), Some("player")).unwrap(),
            SpriteSource::Atlas {
                atlas: "res://sheet.ptatlas".to_string(),
                frame: "player".to_string()
            }
        );
    }

    #[test]
    fn report_flags_unknown_frames_and_unreferenced_ones() {
        let dir = project("report");
        let uses = vec![
            AtlasUse {
                scene: "res://scenes/main.ptscn".to_string(),
                node: "player".to_string(),
                atlas: "res://assets/sheet.ptatlas".to_string(),
                frame: "player".to_string(),
            },
            AtlasUse {
                scene: "res://scenes/main.ptscn".to_string(),
                node: "ghost".to_string(),
                atlas: "res://assets/sheet.ptatlas".to_string(),
                frame: "ghost".to_string(),
            },
        ];
        let (errors, warnings) = atlas_report(&dir, &uses, &[]);
        assert_eq!(errors.len(), 1, "got: {errors:?}");
        assert!(errors[0].contains("no frame \"ghost\""), "got: {errors:?}");
        assert!(
            errors[0].contains("player"),
            "should list alternatives: {errors:?}"
        );
        assert_eq!(warnings.len(), 1, "got: {warnings:?}");
        assert!(warnings[0].contains("\"enemy\""), "got: {warnings:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_sidecar_is_an_error_not_a_skip() {
        let dir = project("missing");
        let uses = vec![AtlasUse {
            scene: "res://scenes/main.ptscn".to_string(),
            node: "player".to_string(),
            atlas: "res://assets/nope.ptatlas".to_string(),
            frame: "player".to_string(),
        }];
        let (errors, warnings) = atlas_report(&dir, &uses, &[]);
        assert_eq!(errors.len(), 1, "got: {errors:?}");
        assert!(errors[0].contains("cannot read atlas"), "got: {errors:?}");
        assert!(warnings.is_empty(), "got: {warnings:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn report_checks_animations() {
        let dir = project("anim");
        std::fs::write(
            dir.join("assets").join("sheet.ptatlas"),
            r#"format_version = 1
texture = "sheet.png"
size = [64, 32]

[frames.f1]
x = 0
y = 0
w = 32
h = 32

[frames.f2]
x = 32
y = 0
w = 32
h = 32

[animations.walk]
frames = ["f1", "f2"]
fps = 8.0
loop = true

[animations.idle]
frames = ["f1"]
fps = 4.0
"#,
        )
        .unwrap();

        let anim_uses = vec![
            AnimationUse {
                scene: "res://scenes/main.ptscn".to_string(),
                node: "hero".to_string(),
                atlas: "res://assets/sheet.ptatlas".to_string(),
                animation: "walk".to_string(),
            },
            AnimationUse {
                scene: "res://scenes/main.ptscn".to_string(),
                node: "npc".to_string(),
                atlas: "res://assets/sheet.ptatlas".to_string(),
                animation: "jump".to_string(),
            },
        ];
        let (errors, warnings) = atlas_report(&dir, &[], &anim_uses);
        assert_eq!(errors.len(), 1, "got errors: {errors:?}");
        assert!(
            errors[0].contains("no animation \"jump\""),
            "got: {errors:?}"
        );
        assert!(
            errors[0].contains("walk"),
            "should list alternatives: {errors:?}"
        );

        // "idle" was unreferenced, so it should produce a warning.
        // "f1" and "f2" were used in "walk", so NO frame warnings!
        assert_eq!(warnings.len(), 1, "got warnings: {warnings:?}");
        assert!(
            warnings[0].contains("animation \"idle\" is never referenced"),
            "got: {warnings:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sheet_path_follows_the_sidecar() {
        let dir = project("sheet");
        assert_eq!(
            sheet_path(&dir, "res://assets/sheet.ptatlas").unwrap(),
            dir.join("assets").join("sheet.png")
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
