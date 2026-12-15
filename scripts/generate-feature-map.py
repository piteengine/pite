#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Generate the interactive Pite Progress Status treemap into site/progress-status/.

Reads docs/developer/features.toml and writes:
  - site/progress-status/index.html
  - site/progress-status/treemap.svg

Usage:
    python3 scripts/generate-feature-map.py
    python3 scripts/generate-feature-map.py --input docs/developer/features.toml --output-dir site/progress-status
"""

from __future__ import annotations

import argparse
import html
import json
import tomllib
from pathlib import Path
from typing import Any

STATUS_META: dict[str, dict[str, str]] = {
    "complete": {
        "label": "Complete / Solid",
        "color": "#0b9387",
        "hover": "#10b3a4",
        "text": "#f3fbfa",
        "badge_bg": "#124d49",
    },
    "basic": {
        "label": "Basic / MVP",
        "color": "#2d7dd2",
        "hover": "#4292e6",
        "text": "#f3f8fe",
        "badge_bg": "#173d66",
    },
    "partial": {
        "label": "Partial / WIP",
        "color": "#c97a20",
        "hover": "#e08e31",
        "text": "#fff8ee",
        "badge_bg": "#59370f",
    },
    "missing": {
        "label": "Missing / Gap",
        "color": "#b84343",
        "hover": "#d15454",
        "text": "#fff4f4",
        "badge_bg": "#541d1d",
    },
    "out_of_scope": {
        "label": "Out of Scope",
        "color": "#343d48",
        "hover": "#44505e",
        "text": "#cfd6de",
        "badge_bg": "#222830",
    },
}

IMPORTANCE_META: dict[str, dict[str, Any]] = {
    "critical": {
        "label": "Critical",
        "color": "#8b2fc9",
        "hover": "#a347e0",
        "text": "#fbf5ff",
        "badge_bg": "#3d1459",
        "weight": 8,
    },
    "high": {
        "label": "High",
        "color": "#5850ec",
        "hover": "#736cf5",
        "text": "#f4f3ff",
        "badge_bg": "#232066",
        "weight": 4,
    },
    "medium": {
        "label": "Medium",
        "color": "#4a6b82",
        "hover": "#5d839e",
        "text": "#f2f7fa",
        "badge_bg": "#223340",
        "weight": 2,
    },
    "low": {
        "label": "Low",
        "color": "#323a45",
        "hover": "#434e5c",
        "text": "#cfd6de",
        "badge_bg": "#1e2329",
        "weight": 1,
    },
}


def load_manifest(path: Path) -> dict[str, Any]:
    with path.open("rb") as f:
        raw = tomllib.load(f)

    weights_map: dict[str, int] = raw.get("weights", {"S": 1, "M": 2, "L": 4, "XL": 6})
    imp_weights_map: dict[str, int] = raw.get(
        "importance_weights", {"critical": 8, "high": 4, "medium": 2, "low": 1}
    )
    subsystems = []
    feat_counter = 0

    for sub in raw.get("subsystems", []):
        groups = []
        sub_weight = 0
        sub_imp_weight = 0
        for grp in sub.get("groups", []):
            features = []
            grp_weight = 0
            grp_imp_weight = 0
            for feat in grp.get("features", []):
                status = feat.get("status", "missing")
                if status not in STATUS_META:
                    raise ValueError(
                        f"Invalid status '{status}' on feature '{feat.get('name')}'"
                    )
                importance = feat.get("importance", "medium")
                if importance not in IMPORTANCE_META:
                    raise ValueError(
                        f"Invalid importance '{importance}' on feature '{feat.get('name')}'"
                    )

                w_raw = feat.get("weight", "M")
                weight = (
                    int(w_raw)
                    if isinstance(w_raw, int)
                    else int(weights_map.get(str(w_raw), 2))
                )
                imp_weight = int(imp_weights_map.get(importance, 2))
                feat_counter += 1
                features.append(
                    {
                        "id": f"f{feat_counter}",
                        "name": feat["name"],
                        "status": status,
                        "weight_label": str(w_raw),
                        "weight": weight,
                        "importance": importance,
                        "importance_weight": imp_weight,
                        "crates": feat.get("crates", []),
                        "files": feat.get("files", []),
                        "notes": feat.get("notes", ""),
                    }
                )
                grp_weight += weight
                grp_imp_weight += imp_weight
            if features:
                groups.append(
                    {
                        "id": grp["id"],
                        "name": grp["name"],
                        "weight": grp_weight,
                        "importance_weight": grp_imp_weight,
                        "features": features,
                    }
                )
                sub_weight += grp_weight
                sub_imp_weight += grp_imp_weight
        if groups:
            subsystems.append(
                {
                    "id": sub["id"],
                    "name": sub["name"],
                    "description": sub.get("description", ""),
                    "weight": sub_weight,
                    "importance_weight": sub_imp_weight,
                    "groups": groups,
                }
            )

    return {
        "meta": raw.get("meta", {"title": "Pite Progress Status", "subtitle": ""}),
        "subsystems": subsystems,
    }


def squarify(
    items: list[tuple[Any, float]], x: float, y: float, w: float, h: float
) -> list[tuple[Any, float, float, float, float]]:
    """Bruls-Huizing-van Wijk squarified treemap layout."""
    if not items or w <= 0 or h <= 0:
        return []
    total = sum(val for _, val in items)
    if total <= 0:
        return []

    area = w * h
    scaled = [(obj, val * area / total) for obj, val in items if val > 0]
    scaled.sort(key=lambda t: t[1], reverse=True)

    rects: list[tuple[Any, float, float, float, float]] = []

    def worst(row: list[tuple[Any, float]], side: float) -> float:
        if not row or side <= 0:
            return float("inf")
        s = sum(v for _, v in row)
        rmax = max(v for _, v in row)
        rmin = min(v for _, v in row)
        s2 = s * s
        side2 = side * side
        return max((side2 * rmax) / s2, s2 / (side2 * rmin))

    def layout_row(
        row: list[tuple[Any, float]], rx: float, ry: float, rw: float, rh: float
    ) -> tuple[float, float, float, float]:
        s = sum(v for _, v in row)
        if rw >= rh:
            strip_w = s / rh if rh > 0 else 0
            cy = ry
            for obj, v in row:
                ch = v / strip_w if strip_w > 0 else 0
                rects.append((obj, rx, cy, strip_w, ch))
                cy += ch
            return rx + strip_w, ry, rw - strip_w, rh
        else:
            strip_h = s / rw if rw > 0 else 0
            cx = rx
            for obj, v in row:
                cw = v / strip_h if strip_h > 0 else 0
                rects.append((obj, cx, ry, cw, strip_h))
                cx += cw
            return rx, ry + strip_h, rw, rh - strip_h

    cx, cy, cw, ch = x, y, w, h
    row: list[tuple[Any, float]] = []
    for item in scaled:
        side = min(cw, ch)
        if not row or worst(row + [item], side) <= worst(row, side):
            row.append(item)
        else:
            cx, cy, cw, ch = layout_row(row, cx, cy, cw, ch)
            row = [item]
    if row:
        layout_row(row, cx, cy, cw, ch)
    return rects


def _render_svg_panel(
    parts: list[str],
    data: dict[str, Any],
    mode: str,
    px: float,
    py: float,
    pw: float,
    ph: float,
) -> None:
    is_imp = mode == "importance"
    sub_key = "importance_weight" if is_imp else "weight"
    meta_map = IMPORTANCE_META if is_imp else STATUS_META
    panel_title = (
        "Game-Dev Importance (Area & Color = Importance)"
        if is_imp
        else "Engineering Status & Scope (Area = Complexity, Color = Status)"
    )

    parts.append(
        f'<rect x="{px:.1f}" y="{py:.1f}" width="{pw:.1f}" height="{ph:.1f}" '
        f'rx="8" fill="#101419" stroke="#2A3138" stroke-width="1.5"/>'
    )
    parts.append(
        f'<text x="{px + 12:.1f}" y="{py + 22:.1f}" fill="#E6E9EC" '
        f'font-size="13.5" font-weight="700">{html.escape(panel_title)}</text>'
    )

    tx, ty, tw, th = px + 6, py + 32, pw - 12, ph - 38
    sub_items = [(s, float(s[sub_key])) for s in data["subsystems"]]
    for sub, sx, sy, sw, sh in squarify(sub_items, tx, ty, tw, th):
        gap = 2.5
        bx, by, bw, bh = sx + gap, sy + gap, max(0.0, sw - 2 * gap), max(0.0, sh - 2 * gap)
        parts.append(
            f'<rect x="{bx:.1f}" y="{by:.1f}" width="{bw:.1f}" height="{bh:.1f}" '
            f'rx="5" fill="#14181D" stroke="#2A3138" stroke-width="1.2"/>'
        )
        sub_hdr = 20
        if bw > 64 and bh > 32:
            max_sub_chars = max(4, int((bw - 14) / 7.2))
            sub_lbl = sub["name"]
            if len(sub_lbl) > max_sub_chars:
                sub_lbl = sub_lbl[: max_sub_chars - 1] + "…"
            parts.append(
                f'<text x="{bx + 7:.1f}" y="{by + 14.5:.1f}" fill="#E6E9EC" '
                f'font-size="11" font-weight="700">{html.escape(sub_lbl)}</text>'
            )
        feats = [f for g in sub["groups"] for f in g["features"]]
        feat_items = [(f, float(f[sub_key])) for f in feats]
        ix, iy = bx + 3, by + sub_hdr + 1
        iw, ih = max(0.0, bw - 6), max(0.0, bh - sub_hdr - 4)
        for feat, fx, fy, fw, fh in squarify(feat_items, ix, iy, iw, ih):
            fg = 1.5
            rx, ry, rw, rh = fx + fg, fy + fg, max(0.0, fw - 2 * fg), max(0.0, fh - 2 * fg)
            if rw <= 1 or rh <= 1:
                continue
            m = meta_map[feat["importance"] if is_imp else feat["status"]]
            parts.append(
                f'<rect x="{rx:.1f}" y="{ry:.1f}" width="{rw:.1f}" height="{rh:.1f}" '
                f'rx="3" fill="{m["color"]}" stroke="#0B0E11" stroke-width="0.9"/>'
            )
            if rw > 46 and rh > 20:
                max_chars = max(4, int((rw - 10) / 7.0))
                lbl = feat["name"]
                if len(lbl) > max_chars:
                    lbl = lbl[: max_chars - 1] + "…"
                parts.append(
                    f'<svg x="{rx:.1f}" y="{ry:.1f}" width="{rw:.1f}" height="{rh:.1f}" overflow="hidden">'
                    f'<text x="5" y="14.5" fill="{m["text"]}" '
                    f'font-size="10.5" font-weight="600">{html.escape(lbl)}</text></svg>'
                )


def generate_static_svg(data: dict[str, Any], width: int = 2000, height: int = 1040) -> str:
    """Emit a crisp side-by-side dual SVG treemap."""
    pad = 16
    header_h = 84
    panel_gap = 14
    pw = (width - 2 * pad - panel_gap) / 2
    ph = height - header_h - pad

    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
        f'width="{width}" height="{height}" font-family="Inter, Segoe UI, system-ui, sans-serif">',
        f'<rect width="{width}" height="{height}" fill="#0B0E11"/>',
        f'<text x="{pad}" y="32" fill="#E6E9EC" font-size="22" font-weight="700">'
        f'{html.escape(data["meta"].get("title", "Pite Progress Status"))}</text>',
        f'<text x="{pad}" y="54" fill="#9AA3AD" font-size="13">'
        f'{html.escape(data["meta"].get("subtitle", ""))}</text>',
    ]

    _render_svg_panel(parts, data, "status", pad, header_h, pw, ph)
    _render_svg_panel(parts, data, "importance", pad + pw + panel_gap, header_h, pw, ph)
    parts.append("</svg>")
    return "\n".join(parts)


def main() -> int:
    repo_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description="Generate Pite Progress Status treemap.")
    parser.add_argument(
        "--input",
        type=Path,
        default=repo_root / "docs" / "developer" / "features.toml",
        help="Path to features.toml manifest",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=repo_root / "docs" / "progress-status",
        help="Output directory for index.html and treemap.svg",
    )
    args = parser.parse_args()

    data = load_manifest(args.input)
    args.output_dir.mkdir(parents=True, exist_ok=True)
    out_html = args.output_dir / "index.html"
    out_svg = args.output_dir / "treemap.svg"

    out_svg.write_text(generate_static_svg(data), encoding="utf-8")

    html_template = (repo_root / "scripts" / "feature-map" / "template.html").read_text(
        encoding="utf-8"
    )

    html_text = (
        html_template.replace(
            "__TITLE__", html.escape(data["meta"].get("title", "Pite Progress Status"))
        )
        .replace("__DATA_JSON__", json.dumps(data, ensure_ascii=False))
        .replace("__STATUS_JSON__", json.dumps(STATUS_META, ensure_ascii=False))
        .replace("__IMPORTANCE_JSON__", json.dumps(IMPORTANCE_META, ensure_ascii=False))
    )
    out_html.write_text(html_text, encoding="utf-8")

    print(f"Generated {out_html}")
    print(f"Generated {out_svg}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
