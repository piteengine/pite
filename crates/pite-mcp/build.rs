// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::Path;

const SYNC_FILES: &[(&str, &str)] = &[
    ("../../skills/pite-gamedev/SKILL.md", "embedded/SKILL.md"),
    (
        "../../docs/reference/scripting/index.md",
        "embedded/scripting-api.md",
    ),
];

fn main() {
    for (src_rel, dst_rel) in SYNC_FILES {
        println!("cargo:rerun-if-changed={src_rel}");
        let src = Path::new(src_rel);
        if src.is_file() {
            let contents = std::fs::read(src).unwrap_or_else(|e| panic!("read {src_rel}: {e}"));
            let dst = Path::new(dst_rel);
            let existing = std::fs::read(dst).unwrap_or_default();
            if existing != contents {
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(dst, &contents).unwrap_or_else(|e| panic!("write {dst_rel}: {e}"));
            }
        }
    }
}
