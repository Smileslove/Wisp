#!/usr/bin/env python3
"""Generate Wisp's 1024x1024 master PNG icon and macOS AppIcon.icns from SVG.

Uses `assets/wisp-icon.svg` as the single vector source of truth and rasterizes
it via `rsvg-convert`, `resvg`, or macOS native `qlmanage`, then builds
`AppIcon.icns` with `sips` and `iconutil`.
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
import tempfile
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


def rasterize_svg(svg_path: Path, png_out: Path, size: int = ICON_SIZE) -> None:
    """Rasterize `svg_path` to a `size x size` transparent RGBA PNG."""
    if not svg_path.exists():
        raise FileNotFoundError(f"SVG source not found: {svg_path}")

    png_out.parent.mkdir(parents=True, exist_ok=True)

    rsvg = shutil.which("rsvg-convert")
    if rsvg:
        subprocess.run(
            [rsvg, "-w", str(size), "-h", str(size), str(svg_path), "-o", str(png_out)],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        return

    resvg = shutil.which("resvg")
    if resvg:
        subprocess.run(
            [resvg, "-w", str(size), "-h", str(size), str(svg_path), str(png_out)],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        return

    qlmanage = shutil.which("qlmanage")
    if qlmanage:
        with tempfile.TemporaryDirectory(prefix="wisp-svg-") as tmp:
            tmp_dir = Path(tmp)
            subprocess.run(
                [qlmanage, "-t", "-s", str(size), "-o", str(tmp_dir), str(svg_path)],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
            )
            rendered = tmp_dir / f"{svg_path.name}.png"
            if not rendered.exists():
                raise RuntimeError(f"qlmanage did not produce expected PNG: {rendered}")
            shutil.copyfile(rendered, png_out)
        return

    raise RuntimeError(
        "No supported SVG rasterizer found (need `rsvg-convert`, `resvg`, or macOS `qlmanage`)."
    )


def build_icns(master_png: Path, icns_out: Path) -> None:
    """Build a multi-resolution macOS .icns file from a 1024x1024 PNG."""
    sips = shutil.which("sips")
    iconutil = shutil.which("iconutil")
    if not sips or not iconutil:
        raise RuntimeError(
            "macOS `sips` and `iconutil` are required to generate AppIcon.icns"
        )

    icns_out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="wisp-iconset-") as tmp:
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
    parser = argparse.ArgumentParser(description="Generate Wisp app icon assets from SVG.")
    parser.add_argument(
        "--svg",
        type=Path,
        default=repo_root / "assets" / "wisp-icon.svg",
        help="Input master SVG icon path.",
    )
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
    rasterize_svg(args.svg, args.png, ICON_SIZE)
    print(f"Generated {args.png} from {args.svg}")
    if not args.png_only:
        build_icns(args.png, args.icns)
        print(f"Generated {args.icns}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
