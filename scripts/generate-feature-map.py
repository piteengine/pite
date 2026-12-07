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


HTML_TEMPLATE = r"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>__TITLE__</title>
<style>
  :root {
    --bg: #0B0E11;
    --panel: #14181D;
    --panel-2: #171C22;
    --stroke: #2A3138;
    --text: #E6E9EC;
    --faint: #9AA3AD;
    --accent: #0b9387;
    --accent-light: #2bd3bf;
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    height: 100%;
    background: var(--bg);
    color: var(--text);
    font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif;
    overflow: hidden;
  }
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    padding: 10px 14px 12px;
    gap: 8px;
  }
  .topbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: var(--panel);
    border: 1px solid var(--stroke);
    border-radius: 8px;
    padding: 9px 12px;
  }
  .title-block h1 {
    margin: 0;
    font-size: 16.5px;
    font-weight: 700;
    letter-spacing: -0.01em;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .title-dot {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    background: var(--accent);
    display: inline-block;
  }
  .title-block p {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--faint);
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .filter-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: var(--panel);
    border: 1px solid var(--stroke);
    border-radius: 8px;
    padding: 6px 12px;
  }
  .pill-group {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .pill-label {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--faint);
    margin-right: 3px;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: 5px;
    border: 1px solid var(--stroke);
    background: var(--panel-2);
    color: var(--text);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    user-select: none;
    transition: border-color 0.12s, opacity 0.12s;
  }
  .pill:hover { border-color: #485461; }
  .pill.off { opacity: 0.38; }
  .pill .swatch {
    width: 9px;
    height: 9px;
    border-radius: 2.5px;
  }
  .pill .count {
    color: var(--faint);
    font-weight: 500;
  }
  input.search {
    background: var(--bg);
    border: 1px solid var(--stroke);
    border-radius: 6px;
    color: var(--text);
    padding: 5px 10px;
    font-size: 12px;
    width: 210px;
    outline: none;
  }
  input.search:focus { border-color: var(--accent); }
  .btn {
    background: var(--panel-2);
    border: 1px solid var(--stroke);
    color: var(--text);
    border-radius: 6px;
    padding: 5px 10px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    text-decoration: none;
    display: inline-flex;
    align-items: center;
  }
  .btn:hover { border-color: var(--accent); color: var(--accent-light); }

  .subbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 2px;
    font-size: 12px;
  }
  .breadcrumbs {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--faint);
  }
  .crumb {
    color: var(--accent-light);
    cursor: pointer;
    font-weight: 600;
  }
  .crumb:hover { text-decoration: underline; }
  .crumb.current {
    color: var(--text);
    cursor: default;
    text-decoration: none;
  }
  .progress-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--faint);
    font-size: 11.5px;
  }
  .progress-bar {
    width: 190px;
    height: 8px;
    border-radius: 999px;
    background: var(--panel);
    border: 1px solid var(--stroke);
    overflow: hidden;
    display: flex;
  }
  .progress-seg { height: 100%; }

  .dual-grid {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .dual-grid.single {
    grid-template-columns: 1fr;
  }
  .btn.active {
    border-color: var(--accent);
    background: #124d49;
    color: #f3fbfa;
  }
  .map-card {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
    border: 1px solid var(--stroke);
    border-radius: 8px;
    overflow: hidden;
  }
  .map-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 12px;
    border-bottom: 1px solid var(--stroke);
    background: var(--panel-2);
    font-size: 12.5px;
    font-weight: 700;
  }
  .map-sub {
    font-size: 11px;
    font-weight: 500;
    color: var(--faint);
  }
  .canvas-wrap {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  svg.treemap {
    width: 100%;
    height: 100%;
    display: block;
  }
  .tile-group {
    transition: opacity 0.1s ease;
  }
  .tile-group.dimmed {
    opacity: 0.36;
  }
  .tile-group.clone-active rect.tile-rect {
    stroke: #2bd3bf !important;
    stroke-width: 2.5px !important;
  }
  .tooltip {
    position: fixed;
    pointer-events: none;
    z-index: 100;
    max-width: 360px;
    background: #0F1318;
    border: 1px solid #353E47;
    border-radius: 8px;
    padding: 10px 12px;
    box-shadow: 0 12px 32px rgba(0,0,0,0.58);
    font-size: 12px;
    line-height: 1.45;
    display: none;
  }
  .tt-path { color: var(--faint); font-size: 11px; margin-bottom: 3px; }
  .tt-title { font-size: 14px; font-weight: 700; color: var(--text); margin-bottom: 6px; }
  .tt-row { display: flex; align-items: center; gap: 6px; margin-bottom: 6px; flex-wrap: wrap; }
  .tt-badge {
    display: inline-block;
    padding: 2px 7px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 700;
  }
  .tt-meta { color: var(--faint); font-size: 11px; }
  .tt-notes { color: #D4DBE2; margin-top: 4px; }
  .tt-files {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid #232A31;
    font-family: "JetBrains Mono", Consolas, monospace;
    font-size: 10.5px;
    color: var(--accent-light);
  }
</style>
</head>
<body>
<div class="app">
  <div class="topbar">
    <div class="title-block">
      <h1><span class="title-dot"></span><span id="titleText"></span></h1>
      <p id="subtitleText"></p>
    </div>
    <div class="controls">
      <button id="toggleStatusBtn" class="btn active" title="Show/hide Status & Scope map">Status &amp; Scope</button>
      <button id="toggleImportanceBtn" class="btn active" title="Show/hide Game-Dev Importance map">Importance</button>
      <input id="searchInput" class="search" type="search" placeholder="Filter features, crates, notes…" />
      <button id="downloadSvgBtn" class="btn" title="Download side-by-side SVG">Download SVG</button>
      <a href="../" class="btn" title="Back to Pite Documentation">← Docs</a>
    </div>
  </div>

  <div class="filter-bar">
    <div id="statusPills" class="pill-group"></div>
    <div id="importancePills" class="pill-group"></div>
  </div>

  <div class="subbar">
    <div id="breadcrumbs" class="breadcrumbs"></div>
    <div class="progress-wrap">
      <span id="summaryText"></span>
      <div id="progressBar" class="progress-bar"></div>
    </div>
  </div>

  <div class="dual-grid" id="dualGrid">
    <div class="map-card" id="cardStatus">
      <div class="map-header">
        <span>Status &amp; Scope</span>
        <span class="map-sub">Area = Complexity (S–XL) · Color = Engineering Status</span>
      </div>
      <div class="canvas-wrap" id="wrapStatus">
        <svg id="svgStatus" class="treemap" xmlns="http://www.w3.org/2000/svg"></svg>
      </div>
    </div>
    <div class="map-card" id="cardImportance">
      <div class="map-header">
        <span>Game-Dev Importance</span>
        <span class="map-sub">Area &amp; Color = Priority for 2D Games (Critical–Low)</span>
      </div>
      <div class="canvas-wrap" id="wrapImportance">
        <svg id="svgImportance" class="treemap" xmlns="http://www.w3.org/2000/svg"></svg>
      </div>
    </div>
  </div>
</div>

<div class="tooltip" id="tooltip"></div>

<script>
const DATA = __DATA_JSON__;
const STATUS_META = __STATUS_JSON__;
const IMPORTANCE_META = __IMPORTANCE_JSON__;
const STATUS_ORDER = ["complete", "basic", "partial", "missing", "out_of_scope"];
const IMPORTANCE_ORDER = ["critical", "high", "medium", "low"];

const state = {
  activeStatuses: new Set(STATUS_ORDER),
  activeImportances: new Set(IMPORTANCE_ORDER),
  showStatusMap: true,
  showImportanceMap: true,
  search: "",
  zoomSubsystemId: null,
  zoomGroupId: null,
  hoveredFeatId: null,
};

document.getElementById("titleText").textContent = DATA.meta.title || "Pite Progress Status";
document.getElementById("subtitleText").textContent = DATA.meta.subtitle || "";

function squarify(items, x, y, w, h) {
  if (!items.length || w <= 0 || h <= 0) return [];
  const total = items.reduce((acc, it) => acc + it.val, 0);
  if (total <= 0) return [];

  const area = w * h;
  const scaled = items
    .filter(it => it.val > 0)
    .map(it => ({ obj: it.obj, v: it.val * area / total }))
    .sort((a, b) => b.v - a.v);

  const rects = [];
  function worst(row, side) {
    if (!row.length || side <= 0) return Infinity;
    let s = 0, rmax = 0, rmin = Infinity;
    for (const r of row) {
      s += r.v;
      if (r.v > rmax) rmax = r.v;
      if (r.v < rmin) rmin = r.v;
    }
    const s2 = s * s, side2 = side * side;
    return Math.max((side2 * rmax) / s2, s2 / (side2 * rmin));
  }

  function layoutRow(row, rx, ry, rw, rh) {
    const s = row.reduce((a, r) => a + r.v, 0);
    if (rw >= rh) {
      const stripW = rh > 0 ? s / rh : 0;
      let cy = ry;
      for (const r of row) {
        const ch = stripW > 0 ? r.v / stripW : 0;
        rects.push({ obj: r.obj, x: rx, y: cy, w: stripW, h: ch });
        cy += ch;
      }
      return [rx + stripW, ry, rw - stripW, rh];
    } else {
      const stripH = rw > 0 ? s / rw : 0;
      let cx = rx;
      for (const r of row) {
        const cw = stripH > 0 ? r.v / stripH : 0;
        rects.push({ obj: r.obj, x: cx, y: ry, w: cw, h: stripH });
        cx += cw;
      }
      return [rx, ry + stripH, rw, rh - stripH];
    }
  }

  let cx = x, cy = y, cw = w, ch = h;
  let row = [];
  for (const item of scaled) {
    const side = Math.min(cw, ch);
    if (!row.length || worst([...row, item], side) <= worst(row, side)) {
      row.push(item);
    } else {
      [cx, cy, cw, ch] = layoutRow(row, cx, cy, cw, ch);
      row = [item];
    }
  }
  if (row.length) layoutRow(row, cx, cy, cw, ch);
  return rects;
}

function featureMatches(feat) {
  if (!state.activeStatuses.has(feat.status)) return false;
  if (!state.activeImportances.has(feat.importance)) return false;
  if (!state.search) return true;
  const q = state.search.toLowerCase();
  const hay = [
    feat.name,
    feat.notes || "",
    feat.status,
    feat.importance,
    ...(feat.crates || []),
    ...(feat.files || []),
  ].join(" ").toLowerCase();
  return hay.includes(q);
}

function getFilteredTree() {
  const subs = [];
  for (const sub of DATA.subsystems) {
    if (state.zoomSubsystemId && sub.id !== state.zoomSubsystemId) continue;
    const groups = [];
    for (const grp of sub.groups) {
      if (state.zoomGroupId && grp.id !== state.zoomGroupId) continue;
      const feats = grp.features.filter(featureMatches);
      if (feats.length) {
        const weight = feats.reduce((a, f) => a + f.weight, 0);
        const importance_weight = feats.reduce((a, f) => a + f.importance_weight, 0);
        groups.push({ ...grp, features: feats, weight, importance_weight });
      }
    }
    if (groups.length) {
      const weight = groups.reduce((a, g) => a + g.weight, 0);
      const importance_weight = groups.reduce((a, g) => a + g.importance_weight, 0);
      subs.push({ ...sub, groups, weight, importance_weight });
    }
  }
  return subs;
}

function renderPills() {
  const sCounts = Object.fromEntries(STATUS_ORDER.map(s => [s, 0]));
  const iCounts = Object.fromEntries(IMPORTANCE_ORDER.map(i => [i, 0]));
  for (const sub of DATA.subsystems) {
    for (const grp of sub.groups) {
      for (const f of grp.features) {
        sCounts[f.status]++;
        iCounts[f.importance]++;
      }
    }
  }

  const sContainer = document.getElementById("statusPills");
  sContainer.innerHTML = `<span class="pill-label">Status</span>`;
  for (const st of STATUS_ORDER) {
    const meta = STATUS_META[st];
    const btn = document.createElement("div");
    btn.className = "pill" + (state.activeStatuses.has(st) ? "" : " off");
    btn.innerHTML = `<span class="swatch" style="background:${meta.color}"></span><span>${meta.label}</span><span class="count">(${sCounts[st]})</span>`;
    btn.onclick = () => {
      if (state.activeStatuses.has(st)) {
        if (state.activeStatuses.size > 1) state.activeStatuses.delete(st);
      } else {
        state.activeStatuses.add(st);
      }
      render();
    };
    sContainer.appendChild(btn);
  }

  const iContainer = document.getElementById("importancePills");
  iContainer.innerHTML = `<span class="pill-label">Importance</span>`;
  for (const imp of IMPORTANCE_ORDER) {
    const meta = IMPORTANCE_META[imp];
    const btn = document.createElement("div");
    btn.className = "pill" + (state.activeImportances.has(imp) ? "" : " off");
    btn.innerHTML = `<span class="swatch" style="background:${meta.color}"></span><span>${meta.label}</span><span class="count">(${iCounts[imp]})</span>`;
    btn.onclick = () => {
      if (state.activeImportances.has(imp)) {
        if (state.activeImportances.size > 1) state.activeImportances.delete(imp);
      } else {
        state.activeImportances.add(imp);
      }
      render();
    };
    iContainer.appendChild(btn);
  }
}

function renderBreadcrumbs() {
  const bc = document.getElementById("breadcrumbs");
  bc.innerHTML = "";
  const root = document.createElement("span");
  root.textContent = "All Subsystems";
  root.className = "crumb" + (!state.zoomSubsystemId ? " current" : "");
  root.onclick = () => { state.zoomSubsystemId = null; state.zoomGroupId = null; render(); };
  bc.appendChild(root);

  if (state.zoomSubsystemId) {
    const sub = DATA.subsystems.find(s => s.id === state.zoomSubsystemId);
    if (sub) {
      bc.appendChild(document.createTextNode(" / "));
      const sEl = document.createElement("span");
      sEl.textContent = sub.name;
      sEl.className = "crumb" + (!state.zoomGroupId ? " current" : "");
      sEl.onclick = () => { state.zoomGroupId = null; render(); };
      bc.appendChild(sEl);

      if (state.zoomGroupId) {
        const grp = sub.groups.find(g => g.id === state.zoomGroupId);
        if (grp) {
          bc.appendChild(document.createTextNode(" / "));
          const gEl = document.createElement("span");
          gEl.textContent = grp.name;
          gEl.className = "crumb current";
          bc.appendChild(gEl);
        }
      }
    }
  }
}

function renderSummary(subs) {
  const weights = Object.fromEntries(STATUS_ORDER.map(s => [s, 0]));
  let impInScope = 0, impScore = 0, totalCount = 0;

  for (const s of subs) {
    for (const g of s.groups) {
      for (const f of g.features) {
        weights[f.status] += f.weight;
        totalCount++;
        if (f.status !== "out_of_scope") {
          impInScope += f.importance_weight;
          const mult = f.status === "complete" ? 1 : f.status === "basic" ? 0.65 : f.status === "partial" ? 0.35 : 0;
          impScore += f.importance_weight * mult;
        }
      }
    }
  }

  const inScopeWeight = weights.complete + weights.basic + weights.partial + weights.missing;
  const scopeScore = weights.complete + weights.basic * 0.65 + weights.partial * 0.35;
  const scopePct = inScopeWeight > 0 ? Math.round((scopeScore / inScopeWeight) * 100) : 0;
  const impPct = impInScope > 0 ? Math.round((impScore / impInScope) * 100) : 0;

  document.getElementById("summaryText").textContent =
    `${totalCount} features · ${scopePct}% scope readiness · ${impPct}% importance-weighted readiness`;

  const bar = document.getElementById("progressBar");
  bar.innerHTML = "";
  const totalW = inScopeWeight + weights.out_of_scope;
  if (totalW > 0) {
    for (const st of STATUS_ORDER) {
      if (weights[st] <= 0) continue;
      const seg = document.createElement("div");
      seg.className = "progress-seg";
      seg.style.width = `${(weights[st] / totalW) * 100}%`;
      seg.style.background = STATUS_META[st].color;
      bar.appendChild(seg);
    }
  }
}

const tooltip = document.getElementById("tooltip");
function showTooltip(e, feat, sub, grp) {
  const sMeta = STATUS_META[feat.status];
  const iMeta = IMPORTANCE_META[feat.importance];
  const crates = (feat.crates && feat.crates.length) ? feat.crates.join(", ") : "—";
  const files = (feat.files && feat.files.length)
    ? `<div class="tt-files">${feat.files.join("<br/>")}</div>`
    : "";
  tooltip.innerHTML = `
    <div class="tt-path">${sub.name} › ${grp.name}</div>
    <div class="tt-title">${feat.name}</div>
    <div class="tt-row">
      <span class="tt-badge" style="background:${sMeta.badge_bg};color:${sMeta.text};border:1px solid ${sMeta.color}">${sMeta.label}</span>
      <span class="tt-badge" style="background:${iMeta.badge_bg};color:${iMeta.text};border:1px solid ${iMeta.color}">${iMeta.label} Importance</span>
    </div>
    <div class="tt-row">
      <span class="tt-meta">Scope: <strong>${feat.weight_label}</strong> (${feat.weight})</span>
      <span class="tt-meta">· Imp Weight: <strong>${feat.importance_weight}</strong></span>
      <span class="tt-meta">· Crates: <strong>${crates}</strong></span>
    </div>
    <div class="tt-notes">${feat.notes || ""}</div>
    ${files}
  `;
  tooltip.style.display = "block";
  moveTooltip(e);
}
function moveTooltip(e) {
  const pad = 14;
  let x = e.clientX + pad;
  let y = e.clientY + pad;
  const r = tooltip.getBoundingClientRect();
  if (x + r.width > window.innerWidth - 8) x = e.clientX - r.width - pad;
  if (y + r.height > window.innerHeight - 8) y = e.clientY - r.height - pad;
  tooltip.style.left = x + "px";
  tooltip.style.top = y + "px";
}
function hideTooltip() {
  tooltip.style.display = "none";
}

function setHoveredFeature(featId) {
  state.hoveredFeatId = featId;
  const allTiles = document.querySelectorAll(".tile-group");
  for (const el of allTiles) {
    const id = el.getAttribute("data-feat-id");
    if (!featId) {
      el.classList.remove("dimmed", "clone-active");
    } else if (id === featId) {
      el.classList.remove("dimmed");
      el.classList.add("clone-active");
    } else {
      el.classList.add("dimmed");
      el.classList.remove("clone-active");
    }
  }
}

function svgEl(tag, attrs = {}, text = null) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  if (text !== null) el.textContent = text;
  return el;
}

function fitSvgText(el, fullText, maxWidth) {
  if (maxWidth <= 8) { el.textContent = ""; return false; }
  el.textContent = fullText;
  if (el.getComputedTextLength() <= maxWidth) return true;
  let lo = 1, hi = fullText.length;
  let best = "";
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const candidate = fullText.slice(0, mid).trimEnd() + "…";
    el.textContent = candidate;
    if (el.getComputedTextLength() <= maxWidth) {
      best = candidate;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  el.textContent = best;
  return best.length > 1;
}

function drawFeatureLeaf(svg, feat, sub, grp, fx, fy, fw, fh, mode) {
  const fg = 1.5;
  const rx = fx + fg, ry = fy + fg, rw = Math.max(0, fw - 2 * fg), rh = Math.max(0, fh - 2 * fg);
  if (rw <= 2 || rh <= 2) return;

  const isImp = mode === "importance";
  const meta = isImp ? IMPORTANCE_META[feat.importance] : STATUS_META[feat.status];

  const g = svgEl("g", { class: "tile-group", "data-feat-id": feat.id, style: "cursor:pointer;" });
  const rect = svgEl("rect", {
    class: "tile-rect",
    x: rx.toFixed(1), y: ry.toFixed(1), width: rw.toFixed(1), height: rh.toFixed(1),
    rx: 3.5, fill: meta.color, stroke: "#0B0E11", "stroke-width": 1
  });
  g.appendChild(rect);

  g.addEventListener("mouseenter", (e) => {
    setHoveredFeature(feat.id);
    showTooltip(e, feat, sub, grp);
  });
  g.addEventListener("mousemove", moveTooltip);
  g.addEventListener("mouseleave", () => {
    setHoveredFeature(null);
    hideTooltip();
  });
  svg.appendChild(g);

  if (rw > 34 && rh > 20) {
    const inner = svgEl("svg", {
      x: rx.toFixed(1), y: ry.toFixed(1), width: rw.toFixed(1), height: rh.toFixed(1),
      overflow: "hidden", "pointer-events": "none"
    });
    g.appendChild(inner);

    const titleEl = svgEl("text", {
      x: 5, y: 14.5,
      fill: meta.text, "font-size": 11, "font-weight": 600,
      "pointer-events": "none"
    }, "");
    inner.appendChild(titleEl);
    const fitsTitle = fitSvgText(titleEl, feat.name, rw - 10);
    if (!fitsTitle) titleEl.remove();

    if (fitsTitle && rh > 34 && rw > 54) {
      const subText = isImp
        ? `${meta.label} · ${STATUS_META[feat.status].label}`
        : `${feat.weight_label} · ${meta.label}`;
      const subEl = svgEl("text", {
        x: 5, y: 28.5,
        fill: meta.text, opacity: 0.8, "font-size": 9.5,
        "pointer-events": "none"
      }, "");
      inner.appendChild(subEl);
      if (!fitSvgText(subEl, subText, rw - 10)) subEl.remove();
    }
  }
}

function renderOneTreemap(wrapId, svgId, subs, mode) {
  const wrap = document.getElementById(wrapId);
  const svg = document.getElementById(svgId);
  const W = wrap.clientWidth;
  const H = wrap.clientHeight;
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  svg.innerHTML = "";
  svg.appendChild(svgEl("rect", { width: W, height: H, fill: "#0B0E11" }));

  if (!subs.length) {
    svg.appendChild(svgEl("text", {
      x: W / 2, y: H / 2, "text-anchor": "middle",
      fill: "#9AA3AD", "font-size": 13.5
    }, "No features match the current filters."));
    return;
  }

  const weightKey = mode === "importance" ? "importance_weight" : "weight";
  const pad = 5;
  const subItems = subs.map(s => ({ obj: s, val: s[weightKey] }));
  const subRects = squarify(subItems, pad, pad, W - 2 * pad, H - 2 * pad);

  for (const sr of subRects) {
    const sub = sr.obj;
    const gap = 2.5;
    const bx = sr.x + gap, by = sr.y + gap;
    const bw = Math.max(0, sr.w - 2 * gap), bh = Math.max(0, sr.h - 2 * gap);
    if (bw <= 4 || bh <= 4) continue;

    svg.appendChild(svgEl("rect", {
      x: bx.toFixed(1), y: by.toFixed(1), width: bw.toFixed(1), height: bh.toFixed(1),
      rx: 5, fill: "#14181D", stroke: "#2A3138", "stroke-width": 1.2
    }));

    const hdrH = 20;
    if (bw > 48 && bh > 28) {
      const hdrClip = svgEl("svg", {
        x: bx.toFixed(1), y: by.toFixed(1), width: bw.toFixed(1), height: hdrH,
        overflow: "hidden"
      });
      const hdr = svgEl("text", {
        x: 7, y: 14,
        fill: "#E6E9EC", "font-size": 11.5, "font-weight": 700,
        style: "cursor:pointer;"
      }, "");
      hdr.addEventListener("click", () => {
        state.zoomSubsystemId = sub.id;
        state.zoomGroupId = null;
        render();
      });
      hdrClip.appendChild(hdr);
      svg.appendChild(hdrClip);
      if (!fitSvgText(hdr, sub.name, bw - 14)) hdrClip.remove();
    }

    const ix = bx + 3, iy = by + hdrH + 1;
    const iw = Math.max(0, bw - 6), ih = Math.max(0, bh - hdrH - 4);
    const grpItems = sub.groups.map(g => ({ obj: g, val: g[weightKey] }));
    const grpRects = squarify(grpItems, ix, iy, iw, ih);

    for (const gr of grpRects) {
      const grp = gr.obj;
      const showGrpHdr = (state.zoomSubsystemId !== null || (gr.w > 120 && gr.h > 85));
      const gGap = 1.5;
      const gx = gr.x + gGap, gy = gr.y + gGap;
      const gw = Math.max(0, gr.w - 2 * gGap), gh = Math.max(0, gr.h - 2 * gGap);
      if (gw <= 2 || gh <= 2) continue;

      if (showGrpHdr) {
        svg.appendChild(svgEl("rect", {
          x: gx.toFixed(1), y: gy.toFixed(1), width: gw.toFixed(1), height: gh.toFixed(1),
          rx: 4, fill: "#171C22", stroke: "#232A31", "stroke-width": 0.9
        }));
        const gHdrH = 16;
        const gClip = svgEl("svg", {
          x: gx.toFixed(1), y: gy.toFixed(1), width: gw.toFixed(1), height: gHdrH,
          overflow: "hidden"
        });
        const gLbl = svgEl("text", {
          x: 5, y: 12,
          fill: "#9AA3AD", "font-size": 10, "font-weight": 600,
          style: "cursor:pointer;"
        }, "");
        gLbl.addEventListener("click", () => {
          state.zoomSubsystemId = sub.id;
          state.zoomGroupId = grp.id;
          render();
        });
        gClip.appendChild(gLbl);
        svg.appendChild(gClip);
        if (!fitSvgText(gLbl, grp.name, gw - 10)) gClip.remove();

        const featItems = grp.features.map(f => ({ obj: f, val: f[weightKey] }));
        for (const fr of squarify(featItems, gx + 2, gy + gHdrH, Math.max(0, gw - 4), Math.max(0, gh - gHdrH - 2))) {
          drawFeatureLeaf(svg, fr.obj, sub, grp, fr.x, fr.y, fr.w, fr.h, mode);
        }
      } else {
        const featItems = grp.features.map(f => ({ obj: f, val: f[weightKey] }));
        for (const fr of squarify(featItems, gx, gy, gw, gh)) {
          drawFeatureLeaf(svg, fr.obj, sub, grp, fr.x, fr.y, fr.w, fr.h, mode);
        }
      }
    }
  }
}

function renderTreemaps(subs) {
  const grid = document.getElementById("dualGrid");
  const cardS = document.getElementById("cardStatus");
  const cardI = document.getElementById("cardImportance");
  const btnS = document.getElementById("toggleStatusBtn");
  const btnI = document.getElementById("toggleImportanceBtn");

  cardS.style.display = state.showStatusMap ? "flex" : "none";
  cardI.style.display = state.showImportanceMap ? "flex" : "none";
  btnS.classList.toggle("active", state.showStatusMap);
  btnI.classList.toggle("active", state.showImportanceMap);
  grid.classList.toggle("single", !(state.showStatusMap && state.showImportanceMap));

  if (state.showStatusMap) renderOneTreemap("wrapStatus", "svgStatus", subs, "status");
  if (state.showImportanceMap) renderOneTreemap("wrapImportance", "svgImportance", subs, "importance");
}

function render() {
  renderPills();
  renderBreadcrumbs();
  const subs = getFilteredTree();
  renderSummary(subs);
  renderTreemaps(subs);
}

document.getElementById("toggleStatusBtn").addEventListener("click", () => {
  if (state.showStatusMap && !state.showImportanceMap) return;
  state.showStatusMap = !state.showStatusMap;
  renderTreemaps(getFilteredTree());
});

document.getElementById("toggleImportanceBtn").addEventListener("click", () => {
  if (state.showImportanceMap && !state.showStatusMap) return;
  state.showImportanceMap = !state.showImportanceMap;
  renderTreemaps(getFilteredTree());
});

document.getElementById("searchInput").addEventListener("input", (e) => {
  state.search = e.target.value.trim();
  render();
});

document.getElementById("downloadSvgBtn").addEventListener("click", () => {
  const s1 = document.getElementById("svgStatus");
  const s2 = document.getElementById("svgImportance");
  const w1 = s1.viewBox.baseVal.width || 800;
  const h1 = s1.viewBox.baseVal.height || 600;
  const w2 = s2.viewBox.baseVal.width || 800;
  const h2 = s2.viewBox.baseVal.height || 600;
  const totalW = w1 + w2 + 16;
  const totalH = Math.max(h1, h2);
  const combined = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${totalW} ${totalH}" width="${totalW}" height="${totalH}">
    <rect width="${totalW}" height="${totalH}" fill="#0B0E11"/>
    <g transform="translate(0,0)">${s1.innerHTML}</g>
    <g transform="translate(${w1 + 16},0)">${s2.innerHTML}</g>
  </svg>`;
  const blob = new Blob([combined], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = "pite-progress-status.svg";
  a.click();
  URL.revokeObjectURL(url);
});

window.addEventListener("resize", () => renderTreemaps(getFilteredTree()));
render();
</script>
</body>
</html>
"""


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

    html_text = (
        HTML_TEMPLATE.replace(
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
