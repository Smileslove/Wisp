#!/usr/bin/env python3
"""Assemble cross-platform distributable release archives for Wisp."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from datetime import datetime, timezone
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import package_macos  # noqa: E402

APP_NAME = "Wisp"
CARGO_BIN_NAME = "wisp"

TARGET_PLATFORM_LABELS: dict[str, str] = {
    "aarch64-apple-darwin": "macos-arm64",
    "x86_64-apple-darwin": "macos-x86_64",
    "x86_64-pc-windows-msvc": "windows-x86_64",
    "aarch64-pc-windows-msvc": "windows-arm64",
    "x86_64-unknown-linux-gnu": "linux-x86_64",
    "aarch64-unknown-linux-gnu": "linux-arm64",
}

DOC_FILES: tuple[str, ...] = (
    "README.md",
    "README.zh-CN.md",
    "CHANGELOG.md",
    "CHANGELOG.zh-CN.md",
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "THIRD_PARTY_NOTICES.md",
)

LINUX_DESKTOP_ENTRY = """[Desktop Entry]
Type=Application
Name=Wisp
Comment=Local-first, keyboard-first developer scratchpad and workbench
Exec=wisp
Icon=wisp
Terminal=false
Categories=Development;Utility;TextEditor;
StartupNotify=false
"""


def platform_label_for_target(target: str) -> str:
    label = TARGET_PLATFORM_LABELS.get(target)
    if not label:
        supported = ", ".join(sorted(TARGET_PLATFORM_LABELS))
        raise ValueError(f"Unsupported target '{target}'. Supported targets: {supported}")
    return label


def normalize_version_tag(raw_version: str) -> str:
    cleaned = raw_version.strip()
    if not cleaned:
        raise ValueError("Version string must not be empty")
    return cleaned if cleaned.startswith("v") else f"v{cleaned}"


def default_binary_path(repo_root: Path, target: str) -> Path:
    exe = f"{CARGO_BIN_NAME}.exe" if "windows" in target else CARGO_BIN_NAME
    return repo_root / "target" / target / "release" / exe


def copy_doc_files(repo_root: Path, dest_dir: Path) -> None:
    for filename in DOC_FILES:
        src = repo_root / filename
        if src.is_file():
            shutil.copy2(src, dest_dir / filename)


def package_windows(
    repo_root: Path,
    binary_path: Path,
    version_tag: str,
    label: str,
    output_dir: Path,
) -> list[Path]:
    archive_stem = f"{APP_NAME}-{version_tag}-{label}"
    zip_path = output_dir / f"{archive_stem}.zip"
    output_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as tmp:
        stage_dir = Path(tmp) / archive_stem
        stage_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(binary_path, stage_dir / f"{APP_NAME}.exe")
        copy_doc_files(repo_root, stage_dir)

        if zip_path.exists():
            zip_path.unlink()
        with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            for item in sorted(stage_dir.rglob("*")):
                if item.is_file():
                    zf.write(item, arcname=item.relative_to(stage_dir.parent).as_posix())

    return [zip_path]


def package_linux(
    repo_root: Path,
    binary_path: Path,
    version_tag: str,
    label: str,
    output_dir: Path,
) -> list[Path]:
    archive_stem = f"{APP_NAME}-{version_tag}-{label}"
    tar_path = output_dir / f"{archive_stem}.tar.gz"
    output_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as tmp:
        stage_dir = Path(tmp) / archive_stem
        stage_dir.mkdir(parents=True, exist_ok=True)

        dest_bin = stage_dir / "wisp"
        shutil.copy2(binary_path, dest_bin)
        mode = dest_bin.stat().st_mode
        dest_bin.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

        (stage_dir / "wisp.desktop").write_text(LINUX_DESKTOP_ENTRY, encoding="utf-8")
        icon_src = repo_root / "assets" / "wisp-icon.svg"
        if icon_src.is_file():
            shutil.copy2(icon_src, stage_dir / "wisp-icon.svg")
        copy_doc_files(repo_root, stage_dir)

        if tar_path.exists():
            tar_path.unlink()
        with tarfile.open(tar_path, "w:gz") as tf:
            for item in sorted(stage_dir.rglob("*")):
                arcname = item.relative_to(stage_dir.parent).as_posix()
                tf.add(item, arcname=arcname, recursive=False)

    return [tar_path]


def package_macos_release(
    repo_root: Path,
    binary_path: Path,
    version_tag: str,
    plain_version: str,
    label: str,
    output_dir: Path,
    *,
    sign_identity: str = "-",
    no_sign: bool = False,
) -> list[Path]:
    if sys.platform != "darwin":
        raise RuntimeError("macOS release packaging must run on macOS")

    archive_stem = f"{APP_NAME}-{version_tag}-{label}"
    output_dir.mkdir(parents=True, exist_ok=True)
    icns_path = package_macos.ensure_icns(repo_root, regenerate=False)

    with tempfile.TemporaryDirectory() as tmp:
        bundle_path = Path(tmp) / f"{APP_NAME}.app"
        package_macos.assemble_bundle(binary_path, icns_path, plain_version, bundle_path)
        if not no_sign:
            package_macos.sign_bundle(bundle_path, sign_identity, cwd=repo_root)

        dmg_path = output_dir / f"{archive_stem}.dmg"
        package_macos.create_dmg(bundle_path, dmg_path, cwd=repo_root)

        zip_path = output_dir / f"{archive_stem}.zip"
        if zip_path.exists():
            zip_path.unlink()
        ditto = shutil.which("ditto")
        if not ditto:
            raise RuntimeError("`ditto` was not found in PATH")
        subprocess.run(
            [ditto, "-c", "-k", "--sequesterRsrc", "--keepParent", str(bundle_path), str(zip_path)],
            cwd=repo_root,
            check=True,
        )

    return [dmg_path, zip_path]


def extract_changelog_section(changelog_text: str, version: str) -> str | None:
    """Extract the body of a `## [X.Y.Z]` section from a Keep-a-Changelog file."""
    plain = version.strip().lstrip("vV")
    if not plain:
        return None
    header_re = re.compile(
        rf"^##\s+\[?v?{re.escape(plain)}\]?(?:\s*[-–—]\s*.*)?\s*$",
        re.MULTILINE,
    )
    match = header_re.search(changelog_text)
    if not match:
        return None
    rest = changelog_text[match.end() :]
    next_header = re.search(r"^##\s+", rest, re.MULTILINE)
    body = rest[: next_header.start()] if next_header else rest
    cleaned = body.strip()
    return cleaned or None


def build_bilingual_release_notes(repo_root: Path, version: str) -> str | None:
    """Combine English and Simplified Chinese changelog sections for a release."""
    sections: list[str] = []
    en_path = repo_root / "CHANGELOG.md"
    zh_path = repo_root / "CHANGELOG.zh-CN.md"

    if en_path.is_file():
        en_body = extract_changelog_section(en_path.read_text(encoding="utf-8"), version)
        if en_body:
            sections.append(en_body)

    if zh_path.is_file():
        zh_body = extract_changelog_section(zh_path.read_text(encoding="utf-8"), version)
        if zh_body:
            if sections:
                sections.append("## 简体中文更新说明\n\n" + zh_body)
            else:
                sections.append(zh_body)

    if not sections:
        return None
    return "\n\n---\n\n".join(sections) + "\n"


def build_latest_manifest(
    repo_root: Path,
    dist_dir: Path,
    version_tag: str,
    *,
    repo_slug: str = "smileslove/wisp",
    published_at: str | None = None,
) -> dict[str, object]:
    """Build the `latest.json` updater manifest for all packaged platform archives."""
    tag = normalize_version_tag(version_tag)
    plain_version = tag.lstrip("v")
    base_download = f"https://github.com/{repo_slug}/releases/download/{tag}"

    zh_notes = ""
    zh_path = repo_root / "CHANGELOG.zh-CN.md"
    if zh_path.is_file():
        zh_notes = extract_changelog_section(zh_path.read_text(encoding="utf-8"), tag) or ""

    en_notes = ""
    en_path = repo_root / "CHANGELOG.md"
    if en_path.is_file():
        en_notes = extract_changelog_section(en_path.read_text(encoding="utf-8"), tag) or ""

    # Map platform labels to the archive format consumed by the in-app updater.
    platform_archives: dict[str, str] = {
        "macos-arm64": f"{APP_NAME}-{tag}-macos-arm64.zip",
        "macos-x86_64": f"{APP_NAME}-{tag}-macos-x86_64.zip",
        "windows-x86_64": f"{APP_NAME}-{tag}-windows-x86_64.zip",
        "windows-arm64": f"{APP_NAME}-{tag}-windows-arm64.zip",
        "linux-x86_64": f"{APP_NAME}-{tag}-linux-x86_64.tar.gz",
        "linux-arm64": f"{APP_NAME}-{tag}-linux-arm64.tar.gz",
    }

    platforms: dict[str, dict[str, object]] = {}
    for label, filename in platform_archives.items():
        archive_path = dist_dir / filename
        if not archive_path.is_file():
            continue
        data = archive_path.read_bytes()
        platforms[label] = {
            "filename": filename,
            "url": f"{base_download}/{filename}",
            "sha256": hashlib.sha256(data).hexdigest(),
            "size": len(data),
        }

    return {
        "version": plain_version,
        "tag": tag,
        "published_at": published_at or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "release_url": f"https://github.com/{repo_slug}/releases/tag/{tag}",
        "notes_zh": zh_notes,
        "notes_en": en_notes,
        "platforms": platforms,
    }


def write_latest_manifest(
    repo_root: Path,
    dist_dir: Path,
    version_tag: str,
    *,
    repo_slug: str = "smileslove/wisp",
) -> Path:
    """Write `latest.json` into `dist_dir` and return its path."""
    manifest = build_latest_manifest(repo_root, dist_dir, version_tag, repo_slug=repo_slug)
    out_path = dist_dir / "latest.json"
    out_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return out_path


def parse_args(argv: list[str]) -> argparse.Namespace:
    repo_root = SCRIPTS_DIR.parent
    parser = argparse.ArgumentParser(description="Package Wisp release archives for a target triple.")
    parser.add_argument(
        "--target",
        required=True,
        choices=sorted(TARGET_PLATFORM_LABELS),
        help="Rust target triple being packaged.",
    )
    parser.add_argument(
        "--version",
        default=None,
        help="Release version or tag (default: read from Cargo.toml).",
    )
    parser.add_argument(
        "--binary",
        type=Path,
        default=None,
        help="Path to the compiled release binary (default: target/<target>/release/wisp[.exe]).",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=repo_root / "dist",
        help="Directory to write distributable archives (default: dist/).",
    )
    parser.add_argument(
        "--sign-identity",
        default="-",
        help="macOS codesign identity (default: '-' for ad-hoc signing).",
    )
    parser.add_argument(
        "--no-sign",
        action="store_true",
        help="Skip macOS codesign step.",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    repo_root = SCRIPTS_DIR.parent
    workspace_version = package_macos.read_workspace_version(repo_root / "Cargo.toml")
    version_tag = normalize_version_tag(args.version or workspace_version)
    plain_version = version_tag.lstrip("v")
    label = platform_label_for_target(args.target)

    binary_path = args.binary or default_binary_path(repo_root, args.target)
    if not binary_path.is_file():
        raise RuntimeError(f"Compiled binary not found at {binary_path}")

    if "apple-darwin" in args.target:
        artifacts = package_macos_release(
            repo_root,
            binary_path,
            version_tag,
            plain_version,
            label,
            args.output_dir,
            sign_identity=args.sign_identity,
            no_sign=args.no_sign,
        )
    elif "windows" in args.target:
        artifacts = package_windows(repo_root, binary_path, version_tag, label, args.output_dir)
    elif "linux" in args.target:
        artifacts = package_linux(repo_root, binary_path, version_tag, label, args.output_dir)
    else:
        raise RuntimeError(f"Unhandled target: {args.target}")

    for artifact in artifacts:
        print(f"Packaged: {artifact}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
