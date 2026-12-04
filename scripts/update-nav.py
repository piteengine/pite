#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Update zensical.toml navigation to include all node reference pages.

Scans docs/reference/nodes/*.md and synchronizes the { "Nodes" = [ ... ] }
section under Reference in zensical.toml.

Usage:
    python3 scripts/update-nav.py          # Update zensical.toml in-place
    python3 scripts/update-nav.py --check  # Check if zensical.toml is up to date (CI)
"""

import argparse
import re
import sys
from pathlib import Path

INHERITS_PATTERN = re.compile(r"^\*\*Inherits:\*\*\s*`([^`]+)`", re.MULTILINE)

NODES_START_PATTERN = re.compile(r'([ \t]*)\{\s*"Nodes"\s*=\s*\[')

REFERENCE_SECTION_PATTERN = re.compile(
    r'(\{\s*"Reference"\s*=\s*\[)(.*?)(\]\s*\},?)',
    re.DOTALL
)


def find_repo_root() -> Path:
    current = Path(__file__).resolve().parent
    while current != current.parent:
        if (current / "zensical.toml").is_file() and (current / "Cargo.toml").is_file():
            return current
        current = current.parent
    raise FileNotFoundError("Could not find repository root containing zensical.toml and Cargo.toml")


def scan_node_hierarchy(
    nodes_dir: Path,
) -> tuple[list[str], dict[str, list[str]], dict[str, str]]:
    """Scan docs/reference/nodes/ and return (roots, children_by_parent, rel_paths)."""
    if not nodes_dir.is_dir():
        raise FileNotFoundError(f"Nodes directory not found: {nodes_dir}")

    doc_files: list[tuple[str, Path, str]] = []
    for p in nodes_dir.glob("*.md"):
        if p.name == "index.md":
            continue
        doc_files.append((p.stem, p, f"reference/nodes/{p.name}"))
    for p in nodes_dir.glob("*/index.md"):
        stem = p.parent.name
        doc_files.append((stem, p, f"reference/nodes/{stem}/index.md"))

    parents: dict[str, str | None] = {}
    rel_paths: dict[str, str] = {}
    for stem, path, rel in doc_files:
        text = path.read_text(encoding="utf-8")
        m = INHERITS_PATTERN.search(text)
        parents[stem] = m.group(1) if m else None
        rel_paths[stem] = rel

    stems = sorted(rel_paths.keys(), key=str.lower)
    stem_set = set(stems)

    roots: list[str] = []
    children: dict[str, list[str]] = {s: [] for s in stems}
    for stem in stems:
        parent = parents[stem]
        if parent and parent in stem_set:
            children[parent].append(stem)
        else:
            roots.append(stem)

    return roots, children, rel_paths


def _append_node_entries(
    lines: list[str],
    name: str,
    children: dict[str, list[str]],
    rel_paths: dict[str, str],
    indent: str,
) -> None:
    kids = children.get(name, [])
    rel = rel_paths[name]
    if not kids:
        lines.append(f'{indent}"{rel}",')
        return
    lines.append(f'{indent}{{ "{name}" = [')
    child_indent = indent + "    "
    lines.append(f'{child_indent}"{rel}",')
    for kid in kids:
        _append_node_entries(lines, kid, children, rel_paths, child_indent)
    lines.append(f"{indent}]}},")


def build_nodes_toml_block(
    roots: list[str],
    children: dict[str, list[str]],
    rel_paths: dict[str, str],
    indent: str = "      ",
) -> str:
    lines = [f'{indent}{{ "Nodes" = [']
    inner_indent = indent + "    "
    lines.append(f'{inner_indent}"reference/nodes/index.md",')
    for root in roots:
        _append_node_entries(lines, root, children, rel_paths, inner_indent)
    lines.append(f"{indent}]}},")
    return "\n".join(lines)


def _find_nodes_section_span(content: str) -> tuple[int, int] | None:
    """Find the (start, end) span of `{ "Nodes" = [ ... ] },` handling nested brackets."""
    m = NODES_START_PATTERN.search(content)
    if not m:
        return None
    bracket_start = m.end() - 1
    depth = 0
    in_string = False
    escaped = False
    i = bracket_start
    while i < len(content):
        ch = content[i]
        if escaped:
            escaped = False
        elif in_string:
            if ch == "\\":
                escaped = True
            elif ch == '"':
                in_string = False
        else:
            if ch == '"':
                in_string = True
            elif ch == "[":
                depth += 1
            elif ch == "]":
                depth -= 1
                if depth == 0:
                    end = i + 1
                    rest = content[end:]
                    tail_match = re.match(r"\s*\},?", rest)
                    if not tail_match:
                        return None
                    return m.start(), end + tail_match.end()
        i += 1
    return None


def update_zensical_content(
    content: str,
    roots: list[str],
    children: dict[str, list[str]],
    rel_paths: dict[str, str],
) -> str:
    nodes_block = build_nodes_toml_block(roots, children, rel_paths)

    span = _find_nodes_section_span(content)
    if span is not None:
        start, end = span
        return content[:start] + nodes_block + content[end:]

    # Insert into Reference section if not present
    ref_match = REFERENCE_SECTION_PATTERN.search(content)
    if not ref_match:
        raise ValueError("Could not find { \"Reference\" = [ ... ] } section in zensical.toml")

    start, body, end = ref_match.group(1), ref_match.group(2).rstrip(), ref_match.group(3)
    updated_body = f"{body}\n{nodes_block}\n  "
    return content[:ref_match.start()] + start + updated_body + end + content[ref_match.end():]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify whether zensical.toml is up-to-date without modifying it.",
    )
    args = parser.parse_args()

    root = find_repo_root()
    zensical_path = root / "zensical.toml"
    nodes_dir = root / "docs" / "reference" / "nodes"

    roots, children, rel_paths = scan_node_hierarchy(nodes_dir)
    node_count = len(rel_paths)
    original_text = zensical_path.read_text(encoding="utf-8")
    updated_text = update_zensical_content(original_text, roots, children, rel_paths)

    if args.check:
        if original_text != updated_text:
            print(
                "Error: zensical.toml navigation is out of date with docs/reference/nodes/*.md.",
                file=sys.stderr,
            )
            print("Run 'python3 scripts/update-nav.py' to update it.", file=sys.stderr)
            return 1
        print("zensical.toml navigation is up-to-date.")
        return 0

    if original_text != updated_text:
        zensical_path.write_text(updated_text, encoding="utf-8")
        print(f"Updated {zensical_path.relative_to(root)} with {node_count} node references.")
    else:
        print(f"{zensical_path.relative_to(root)} is already up-to-date.")

    return 0


if __name__ == "__main__":
    sys.exit(main())
