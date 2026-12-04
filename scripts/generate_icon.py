#!/usr/bin/env python3
"""Generate Jotray's 1024x1024 master PNG icon and macOS AppIcon.icns bundle.

Uses only the Python standard library for deterministic SDF anti-aliased rendering,
plus macOS `sips` and `iconutil` when building `.icns`.
"""

from __future__ import annotations

import argparse
import math
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ICON_SIZE = 1024

ICONSET_SPECS: list[tuple[str, int]] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    if v < lo:
        return lo
    if v > hi:
        return hi
    return v


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = clamp((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def sd_rounded_box(
    px: float, py: float, cx: float, cy: float, hx: float, hy: float, r: float
) -> float:
    qx = abs(px - cx) - hx + r
    qy = abs(py - cy) - hy + r
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - r


def blend_over(
    dst_r: float,
    dst_g: float,
    dst_b: float,
    dst_a: float,
    src_r: float,
    src_g: float,
    src_b: float,
    src_a: float,
) -> tuple[float, float, float, float]:
    if src_a <= 0.0:
        return dst_r, dst_g, dst_b, dst_a
    out_a = src_a + dst_a * (1.0 - src_a)
    if out_a <= 1e-6:
        return 0.0, 0.0, 0.0, 0.0
    inv = 1.0 / out_a
    out_r = (src_r * src_a + dst_r * dst_a * (1.0 - src_a)) * inv
    out_g = (src_g * src_a + dst_g * dst_a * (1.0 - src_a)) * inv
    out_b = (src_b * src_a + dst_b * dst_a * (1.0 - src_a)) * inv
    return out_r, out_g, out_b, out_a


def render_icon_rgba(size: int = ICON_SIZE) -> bytes:
    """Render Jotray's squircle app icon at `size x size` RGBA8."""
    scale = size / 1024.0
    inv_scale = 1.0 / scale
    aa = 1.2

    # Tile geometry (Apple macOS Big Sur+ grid: 824x824 centered, r=185)
    tile_cx, tile_cy = 512.0, 512.0
    tile_hx, tile_hy, tile_r = 412.0, 412.0, 185.0

    # Floating notepad sheet geometry
    card_x0, card_y0, card_x1, card_y1 = 258.0, 212.0, 766.0, 812.0
    card_cx = (card_x0 + card_x1) * 0.5
    card_cy = (card_y0 + card_y1) * 0.5
    card_hx = (card_x1 - card_x0) * 0.5
    card_hy = (card_y1 - card_y0) * 0.5
    card_r = 52.0

    # Folded dog-ear on top-right corner of the notepad sheet
    fold_size = 132.0
    fold_x = card_x1 - fold_size
    fold_y = card_y0 + fold_size

    # Left syntax-block accent bar inside card
    bar_cx, bar_cy, bar_hx, bar_hy, bar_r = 324.0, 526.0, 11.0, 198.0, 11.0

    # Horizontal code/note line pills: (cx, cy, hx, hy, r, (R, G, B))
    pills: list[tuple[float, float, float, float, float, tuple[float, float, float]]] = [
        # Title / block header row
        (406.0, 354.0, 42.0, 18.0, 18.0, (59.0, 130.0, 246.0)),
        (560.0, 354.0, 92.0, 18.0, 18.0, (30.0, 41.0, 59.0)),
        # Body line 1
        (526.0, 452.0, 162.0, 16.0, 16.0, (71.0, 85.0, 105.0)),
        # Body line 2
        (492.0, 540.0, 128.0, 16.0, 16.0, (100.0, 116.0, 139.0)),
        # Indented code token row
        (428.0, 628.0, 46.0, 16.0, 16.0, (14.0, 165.0, 233.0)),
        (568.0, 628.0, 76.0, 16.0, 16.0, (148.0, 163.0, 184.0)),
        # Footer short line
        (454.0, 706.0, 90.0, 14.0, 14.0, (148.0, 163.0, 184.0)),
    ]

    out = bytearray(size * size * 4)
    idx = 0

    for py_i in range(size):
        y = (py_i + 0.5) * inv_scale
        # Precompute vertical gradient factors
        tile_t = clamp((y - (tile_cy - tile_hy)) / (2.0 * tile_hy))
        bg_r = 35.0 + (17.0 - 35.0) * tile_t
        bg_g = 43.0 + (22.0 - 43.0) * tile_t
        bg_b = 59.0 + (32.0 - 59.0) * tile_t

        card_t = clamp((y - card_y0) / (card_y1 - card_y0))
        sheet_r = 250.0 + (234.0 - 250.0) * card_t
        sheet_g = 252.0 + (240.0 - 252.0) * card_t
        sheet_b = 255.0 + (248.0 - 255.0) * card_t

        # Pre-filter pills whose vertical band intersects this scanline
        row_pills = [p for p in pills if abs(y - p[1]) <= p[3] + aa + 1.0]

        for px_i in range(size):
            x = (px_i + 0.5) * inv_scale
            r = g = b = a = 0.0

            # 1. Outer tile drop shadow
            d_shadow = sd_rounded_box(
                x, y - 16.0, tile_cx, tile_cy, tile_hx, tile_hy, tile_r
            )
            if d_shadow < 36.0:
                shadow_a = 0.28 * (1.0 - smoothstep(-4.0, 36.0, d_shadow))
                if shadow_a > 0.001:
                    r, g, b, a = blend_over(r, g, b, a, 0.0, 0.0, 0.0, shadow_a)

            # 2. Main squircle tile
            d_tile = sd_rounded_box(x, y, tile_cx, tile_cy, tile_hx, tile_hy, tile_r)
            if d_tile < aa:
                tile_cov = 1.0 - smoothstep(-aa, aa, d_tile)
                # Subtle radial ambient glow behind the notepad
                dx_glow = (x - 512.0) / 360.0
                dy_glow = (y - 380.0) / 360.0
                glow = max(0.0, 1.0 - (dx_glow * dx_glow + dy_glow * dy_glow))
                tr = bg_r + 24.0 * glow * glow
                tg = bg_g + 42.0 * glow * glow
                tb = bg_b + 74.0 * glow * glow

                # Subtle inner 2px rim highlight
                if d_tile > -4.0:
                    rim = smoothstep(-4.0, -1.0, d_tile) * (0.20 if y < 512.0 else 0.07)
                    tr = tr * (1.0 - rim) + 255.0 * rim
                    tg = tg * (1.0 - rim) + 255.0 * rim
                    tb = tb * (1.0 - rim) + 255.0 * rim

                r, g, b, a = blend_over(r, g, b, a, tr, tg, tb, tile_cov)

                # 3. Notepad card drop shadow (clipped inside tile)
                d_cshadow = sd_rounded_box(
                    x, y - 18.0, card_cx, card_cy, card_hx, card_hy, card_r
                )
                if d_cshadow < 42.0:
                    cs_a = 0.36 * (1.0 - smoothstep(-6.0, 42.0, d_cshadow)) * tile_cov
                    if cs_a > 0.001:
                        r, g, b, a = blend_over(r, g, b, a, 4.0, 8.0, 18.0, cs_a)

                # 4. Notepad card with folded top-right dog-ear
                d_card = sd_rounded_box(x, y, card_cx, card_cy, card_hx, card_hy, card_r)
                # Diagonal cut plane from (fold_x, card_y0) to (card_x1, fold_y):
                # keeps the main sheet where (x - fold_x) - (y - card_y0) <= 0
                diag = ((x - fold_x) - (y - card_y0)) * 0.70710678
                d_body = max(d_card, diag)
                if d_body < aa:
                    body_cov = (1.0 - smoothstep(-aa, aa, d_body)) * tile_cov
                    r, g, b, a = blend_over(
                        r, g, b, a, sheet_r, sheet_g, sheet_b, body_cov
                    )

                    # Soft crease shadow cast by folded flap onto sheet
                    if x > fold_x - 24.0 and y < fold_y + 24.0:
                        d_flap_shadow = max(fold_x - x, y - fold_y)
                        if d_flap_shadow < 22.0:
                            fs_a = (
                                0.14
                                * (1.0 - smoothstep(-2.0, 22.0, d_flap_shadow))
                                * body_cov
                            )
                            if fs_a > 0.001:
                                r, g, b, a = blend_over(
                                    r, g, b, a, 15.0, 23.0, 42.0, fs_a
                                )

                    # 5. Folded corner triangle flap (x >= fold_x, y <= fold_y, inside d_body)
                    d_flap = max(fold_x - x, y - fold_y)
                    if d_flap < aa:
                        flap_cov = (1.0 - smoothstep(-aa, aa, d_flap)) * body_cov
                        r, g, b, a = blend_over(
                            r, g, b, a, 203.0, 215.0, 232.0, flap_cov
                        )

                    # 6. Left syntax-block accent bar
                    if abs(x - bar_cx) <= bar_hx + aa + 1.0:
                        d_bar = sd_rounded_box(
                            x, y, bar_cx, bar_cy, bar_hx, bar_hy, bar_r
                        )
                        if d_bar < aa:
                            bar_cov = (1.0 - smoothstep(-aa, aa, d_bar)) * body_cov
                            bt = clamp((y - (bar_cy - bar_hy)) / (2.0 * bar_hy))
                            br = 59.0 + (14.0 - 59.0) * bt
                            bg_c = 130.0 + (165.0 - 130.0) * bt
                            bb = 246.0 + (233.0 - 246.0) * bt
                            r, g, b, a = blend_over(r, g, b, a, br, bg_c, bb, bar_cov)

                    # 7. Horizontal code/note lines
                    for pcx, pcy, phx, phy, pr, (cr, cg, cb) in row_pills:
                        if abs(x - pcx) <= phx + aa + 1.0:
                            d_pill = sd_rounded_box(x, y, pcx, pcy, phx, phy, pr)
                            if d_pill < aa:
                                p_cov = (1.0 - smoothstep(-aa, aa, d_pill)) * body_cov
                                r, g, b, a = blend_over(r, g, b, a, cr, cg, cb, p_cov)

            out[idx] = int(clamp(r, 0.0, 255.0) + 0.5)
            out[idx + 1] = int(clamp(g, 0.0, 255.0) + 0.5)
            out[idx + 2] = int(clamp(b, 0.0, 255.0) + 0.5)
            out[idx + 3] = int(clamp(a * 255.0, 0.0, 255.0) + 0.5)
            idx += 4

    return bytes(out)


def write_png_rgba(path: Path, width: int, height: int, rgba: bytes) -> None:
    """Write a standard RGBA8 PNG using Python stdlib zlib."""
    path.parent.mkdir(parents=True, exist_ok=True)
    stride = width * 4
    raw = bytearray((stride + 1) * height)
    dst = 0
    for y in range(height):
        raw[dst] = 0  # Filter type 0 (None)
        dst += 1
        src = y * stride
        raw[dst : dst + stride] = rgba[src : src + stride]
        dst += stride

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag)
        crc = zlib.crc32(payload, crc) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    png_bytes = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", idat)
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png_bytes)


def build_icns(master_png: Path, icns_out: Path) -> None:
    """Build a multi-resolution macOS .icns file from a 1024x1024 PNG."""
    sips = shutil.which("sips")
    iconutil = shutil.which("iconutil")
    if not sips or not iconutil:
        raise RuntimeError(
            "macOS `sips` and `iconutil` are required to generate AppIcon.icns"
        )

    icns_out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="jotray-iconset-") as tmp:
        iconset_dir = Path(tmp) / "AppIcon.iconset"
        iconset_dir.mkdir()
        for filename, px in ICONSET_SPECS:
            target = iconset_dir / filename
            if px == ICON_SIZE:
                shutil.copyfile(master_png, target)
            else:
                subprocess.run(
                    [
                        sips,
                        "-z",
                        str(px),
                        str(px),
                        str(master_png),
                        "--out",
                        str(target),
                    ],
                    check=True,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                )
        subprocess.run(
            [iconutil, "-c", "icns", str(iconset_dir), "-o", str(icns_out)],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )


def parse_args(argv: list[str]) -> argparse.Namespace:
    repo_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description="Generate Jotray app icon assets.")
    parser.add_argument(
        "--png",
        type=Path,
        default=repo_root / "assets" / "icon-1024.png",
        help="Output path for the 1024x1024 master PNG.",
    )
    parser.add_argument(
        "--icns",
        type=Path,
        default=repo_root / "assets" / "macos" / "AppIcon.icns",
        help="Output path for the macOS AppIcon.icns file.",
    )
    parser.add_argument(
        "--png-only",
        action="store_true",
        help="Only generate the master 1024x1024 PNG without running iconutil.",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    rgba = render_icon_rgba(ICON_SIZE)
    write_png_rgba(args.png, ICON_SIZE, ICON_SIZE, rgba)
    print(f"Generated {args.png}")
    if not args.png_only:
        build_icns(args.png, args.icns)
        print(f"Generated {args.icns}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
