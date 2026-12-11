"""Unit tests for cross-platform release packaging helpers."""

from __future__ import annotations

import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import package_release  # noqa: E402


class PackageReleaseTests(unittest.TestCase):
    def test_normalizes_version_tags_and_target_labels(self) -> None:
        self.assertEqual(package_release.normalize_version_tag("0.1.0"), "v0.1.0")
        self.assertEqual(package_release.normalize_version_tag("v0.2.3"), "v0.2.3")
        self.assertEqual(
            package_release.platform_label_for_target("aarch64-apple-darwin"),
            "macos-arm64",
        )
        self.assertEqual(
            package_release.platform_label_for_target("x86_64-pc-windows-msvc"),
            "windows-x86_64",
        )
        self.assertEqual(
            package_release.platform_label_for_target("x86_64-unknown-linux-gnu"),
            "linux-x86_64",
        )
        with self.assertRaises(ValueError):
            package_release.platform_label_for_target("unknown-target")

    def test_packages_windows_zip_with_expected_layout(self) -> None:
        repo_root = SCRIPTS_DIR.parent
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_exe = root / "wisp.exe"
            fake_exe.write_bytes(b"MZ-fake-pe")
            out_dir = root / "dist"

            artifacts = package_release.package_windows(
                repo_root, fake_exe, "v0.1.0", "windows-x86_64", out_dir
            )
            self.assertEqual(len(artifacts), 1)
            zip_path = artifacts[0]
            self.assertEqual(zip_path.name, "Wisp-v0.1.0-windows-x86_64.zip")
            with zipfile.ZipFile(zip_path, "r") as zf:
                names = set(zf.namelist())
            self.assertIn("Wisp-v0.1.0-windows-x86_64/Wisp.exe", names)
            self.assertIn("Wisp-v0.1.0-windows-x86_64/README.md", names)
            self.assertIn("Wisp-v0.1.0-windows-x86_64/LICENSE-MIT", names)
            self.assertIn("Wisp-v0.1.0-windows-x86_64/LICENSE-APACHE", names)
            self.assertIn("Wisp-v0.1.0-windows-x86_64/THIRD_PARTY_NOTICES.md", names)

    def test_packages_linux_tarball_with_desktop_entry_and_icon(self) -> None:
        repo_root = SCRIPTS_DIR.parent
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = root / "wisp"
            fake_bin.write_bytes(b"#!/bin/sh\necho ok\n")
            out_dir = root / "dist"

            artifacts = package_release.package_linux(
                repo_root, fake_bin, "v0.1.0", "linux-x86_64", out_dir
            )
            self.assertEqual(len(artifacts), 1)
            tar_path = artifacts[0]
            self.assertEqual(tar_path.name, "Wisp-v0.1.0-linux-x86_64.tar.gz")
            with tarfile.open(tar_path, "r:gz") as tf:
                names = set(tf.getnames())
            self.assertIn("Wisp-v0.1.0-linux-x86_64/wisp", names)
            self.assertIn("Wisp-v0.1.0-linux-x86_64/wisp.desktop", names)
            self.assertIn("Wisp-v0.1.0-linux-x86_64/wisp-icon.svg", names)
            self.assertIn("Wisp-v0.1.0-linux-x86_64/LICENSE-MIT", names)

    def test_extracts_bilingual_release_notes_from_changelogs(self) -> None:
        sample = """# Changelog

## [Unreleased]

## [0.2.0] - 2026-12-10
### Added
- Feature B

## [0.1.0] - 2026-12-05
### Added
- Feature A
"""
        self.assertEqual(
            package_release.extract_changelog_section(sample, "v0.1.0"),
            "### Added\n- Feature A",
        )
        self.assertEqual(
            package_release.extract_changelog_section(sample, "0.2.0"),
            "### Added\n- Feature B",
        )
        self.assertIsNone(package_release.extract_changelog_section(sample, "9.9.9"))

        repo_notes = package_release.build_bilingual_release_notes(SCRIPTS_DIR.parent, "v0.1.0")
        self.assertIsNotNone(repo_notes)
        assert repo_notes is not None
        self.assertIn("### Added", repo_notes)
        self.assertIn("## 简体中文更新说明", repo_notes)
        self.assertIn("### 新增", repo_notes)

    def test_generates_latest_update_manifest_with_sha256_and_notes(self) -> None:
        repo_root = SCRIPTS_DIR.parent
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            arm_zip = dist / "Wisp-v0.1.0-macos-arm64.zip"
            win_zip = dist / "Wisp-v0.1.0-windows-x86_64.zip"
            arm_zip.write_bytes(b"fake-macos-zip")
            win_zip.write_bytes(b"fake-win-zip")

            manifest = package_release.build_latest_manifest(
                repo_root, dist, "v0.1.0", published_at="2026-12-12T00:00:00Z"
            )
            self.assertEqual(manifest["version"], "0.1.0")
            self.assertEqual(manifest["tag"], "v0.1.0")
            platforms = manifest["platforms"]
            assert isinstance(platforms, dict)
            self.assertIn("macos-arm64", platforms)
            self.assertIn("windows-x86_64", platforms)
            self.assertEqual(platforms["macos-arm64"]["size"], len(b"fake-macos-zip"))
            self.assertEqual(len(platforms["macos-arm64"]["sha256"]), 64)
            self.assertTrue(manifest["notes_zh"])
            self.assertTrue(manifest["notes_en"])


if __name__ == "__main__":
    unittest.main()
