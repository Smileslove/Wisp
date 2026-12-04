#!/usr/bin/env python3
"""Build, bundle, sign, and optionally install macOS Wisp.app."""

from __future__ import annotations

import argparse
import os
import plistlib
import shutil
import stat
import subprocess
import sys
import tomllib
from pathlib import Path

APP_NAME = "Wisp"
BUNDLE_IDENTIFIER = "io.github.smileslove.wisp"
EXECUTABLE_NAME = "jotray"
MIN_MACOS_VERSION = "13.0"
COPYRIGHT = "Copyright © 2026 smileslove"


def read_workspace_version(cargo_toml: Path) -> str:
    data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
    version = data.get("workspace", {}).get("package", {}).get("version")
    if not isinstance(version, str) or not version.strip():
        raise RuntimeError(f"Could not read [workspace.package].version from {cargo_toml}")
    return version.strip()


def build_info_plist(version: str) -> dict[str, object]:
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": APP_NAME,
        "CFBundleExecutable": EXECUTABLE_NAME,
        "CFBundleIconFile": "AppIcon",
        "CFBundleIdentifier": BUNDLE_IDENTIFIER,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": APP_NAME,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "LSApplicationCategoryType": "public.app-category.developer-tools",
        "LSMinimumSystemVersion": MIN_MACOS_VERSION,
        "LSUIElement": True,
        "NSHighResolutionCapable": True,
        "NSHumanReadableCopyright": COPYRIGHT,
        "NSSupportsAutomaticGraphicsSwitching": True,
    }


def run_step(cmd: list[str], cwd: Path) -> None:
    print(f"+ {' '.join(cmd)}")
    subprocess.run(cmd, cwd=cwd, check=True)


def resolve_binary_path(repo_root: Path, profile: str, target: str | None = None) -> Path:
    base = repo_root / "target"
    if target:
        base = base / target
    return base / ("release" if profile == "release" else "debug") / EXECUTABLE_NAME


def build_binary(repo_root: Path, profile: str, target: str | None = None) -> Path:
    cmd = ["cargo", "build", "--bin", EXECUTABLE_NAME]
    if profile == "release":
        cmd.append("--release")
    if target:
        cmd.extend(["--target", target])
    run_step(cmd, cwd=repo_root)
    binary = resolve_binary_path(repo_root, profile, target)
    if not binary.is_file():
        raise RuntimeError(f"Expected compiled binary at {binary}")
    return binary


def ensure_icns(repo_root: Path, regenerate: bool) -> Path:
    icns_path = repo_root / "assets" / "macos" / "AppIcon.icns"
    if regenerate or not icns_path.is_file():
        run_step([sys.executable, str(repo_root / "scripts" / "generate_icon.py")], cwd=repo_root)
    if not icns_path.is_file():
        raise RuntimeError(f"Missing macOS icon at {icns_path}")
    return icns_path


def assemble_bundle(
    binary_path: Path,
    icns_path: Path,
    version: str,
    bundle_path: Path,
) -> None:
    if bundle_path.exists():
        shutil.rmtree(bundle_path)

    contents_dir = bundle_path / "Contents"
    macos_dir = contents_dir / "MacOS"
    resources_dir = contents_dir / "Resources"
    macos_dir.mkdir(parents=True, exist_ok=True)
    resources_dir.mkdir(parents=True, exist_ok=True)

    # Info.plist & PkgInfo
    plist_bytes = plistlib.dumps(build_info_plist(version), fmt=plistlib.FMT_XML, sort_keys=True)
    (contents_dir / "Info.plist").write_bytes(plist_bytes)
    (contents_dir / "PkgInfo").write_bytes(b"APPL????")

    # Executable
    dest_binary = macos_dir / EXECUTABLE_NAME
    shutil.copy2(binary_path, dest_binary)
    mode = dest_binary.stat().st_mode
    dest_binary.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    # App icon
    shutil.copy2(icns_path, resources_dir / "AppIcon.icns")


def sign_bundle(bundle_path: Path, identity: str, cwd: Path) -> None:
    codesign = shutil.which("codesign")
    if not codesign:
        raise RuntimeError("`codesign` was not found in PATH")
    run_step([codesign, "--force", "--deep", "--sign", identity, str(bundle_path)], cwd=cwd)
    run_step([codesign, "--verify", "--deep", "--strict", str(bundle_path)], cwd=cwd)


def create_dmg(bundle_path: Path, dmg_path: Path, cwd: Path) -> Path:
    hdiutil = shutil.which("hdiutil")
    if not hdiutil:
        raise RuntimeError("`hdiutil` was not found in PATH")
    dmg_path.parent.mkdir(parents=True, exist_ok=True)
    if dmg_path.exists():
        dmg_path.unlink()

    staging = dmg_path.parent / f".{dmg_path.stem}.dmg-staging"
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir(parents=True, exist_ok=True)
    try:
        shutil.copytree(bundle_path, staging / bundle_path.name, symlinks=True)
        (staging / "Applications").symlink_to("/Applications")
        run_step(
            [
                hdiutil,
                "create",
                "-volname",
                APP_NAME,
                "-srcfolder",
                str(staging),
                "-ov",
                "-format",
                "UDZO",
                str(dmg_path),
            ],
            cwd=cwd,
        )
    finally:
        if staging.exists():
            shutil.rmtree(staging)
    return dmg_path


def install_bundle(bundle_path: Path, install_dir: Path) -> Path:
    install_dir.mkdir(parents=True, exist_ok=True)
    target = install_dir / bundle_path.name
    staging = install_dir / f".{bundle_path.name}.staging"
    if staging.exists():
        shutil.rmtree(staging)
    shutil.copytree(bundle_path, staging, symlinks=True)
    if target.exists():
        shutil.rmtree(target)
    staging.rename(target)
    return target


def parse_args(argv: list[str]) -> argparse.Namespace:
    repo_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description="Package Wisp as a macOS .app bundle.")
    parser.add_argument(
        "--profile",
        choices=("release", "debug"),
        default="release",
        help="Cargo build profile to bundle (default: release).",
    )
    parser.add_argument(
        "--skip-build",
        action="store_true",
        help="Reuse the already-compiled binary without running cargo build.",
    )
    parser.add_argument(
        "--regenerate-icon",
        action="store_true",
        help="Re-run scripts/generate_icon.py before assembling the bundle.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=repo_root / "target" / "bundle" / f"{APP_NAME}.app",
        help="Output .app bundle path (default: target/bundle/Wisp.app).",
    )
    parser.add_argument(
        "--sign-identity",
        default="-",
        help="Codesign identity (default: '-' for ad-hoc signing).",
    )
    parser.add_argument(
        "--no-sign",
        action="store_true",
        help="Skip codesign step.",
    )
    parser.add_argument(
        "--target",
        default=None,
        help="Optional Rust target triple (e.g. aarch64-apple-darwin or x86_64-apple-darwin).",
    )
    parser.add_argument(
        "--dmg",
        type=Path,
        default=None,
        help="Optional output path to also package a compressed .dmg disk image.",
    )
    parser.add_argument(
        "--install",
        action="store_true",
        help="Install the packaged Wisp.app into --install-dir (default: /Applications).",
    )
    parser.add_argument(
        "--install-dir",
        type=Path,
        default=Path("/Applications"),
        help="Destination directory when --install is set (default: /Applications).",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    if sys.platform != "darwin":
        print("Error: package_macos.py can only run on macOS.", file=sys.stderr)
        return 1

    args = parse_args(argv)
    repo_root = Path(__file__).resolve().parent.parent
    version = read_workspace_version(repo_root / "Cargo.toml")

    if args.skip_build:
        binary_path = resolve_binary_path(repo_root, args.profile, args.target)
        if not binary_path.is_file():
            raise RuntimeError(
                f"--skip-build requested, but {binary_path} does not exist. Run cargo build first."
            )
    else:
        binary_path = build_binary(repo_root, args.profile, args.target)

    icns_path = ensure_icns(repo_root, regenerate=args.regenerate_icon)
    assemble_bundle(binary_path, icns_path, version, args.output)
    print(f"Assembled {args.output} (v{version})")

    if not args.no_sign:
        sign_bundle(args.output, args.sign_identity, cwd=repo_root)

    if args.dmg is not None:
        dmg_out = create_dmg(args.output, args.dmg, cwd=repo_root)
        print(f"Created DMG {dmg_out}")

    if args.install:
        installed = install_bundle(args.output, args.install_dir)
        print(f"Installed {installed}")
        print("Launch with: open -a Wisp")
    else:
        print(f"Ready: open {args.output}")
        print(f"To install into /Applications, run: python3 scripts/package_macos.py --install")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
