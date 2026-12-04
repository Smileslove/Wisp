"""Unit tests for macOS .app packaging helpers."""

from __future__ import annotations

import plistlib
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import package_macos  # noqa: E402


class PackageMacosTests(unittest.TestCase):
    def test_reads_workspace_version_from_repo_cargo_toml(self) -> None:
        cargo_toml = SCRIPTS_DIR.parent / "Cargo.toml"
        version = package_macos.read_workspace_version(cargo_toml)
        self.assertRegex(version, r"^\d+\.\d+\.\d+")

    def test_resolves_binary_path_with_and_without_target(self) -> None:
        root = Path("/repo")
        self.assertEqual(
            package_macos.resolve_binary_path(root, "release"),
            root / "target" / "release" / "jotray",
        )
        self.assertEqual(
            package_macos.resolve_binary_path(root, "release", "x86_64-apple-darwin"),
            root / "target" / "x86_64-apple-darwin" / "release" / "jotray",
        )

    def test_info_plist_enables_lsuielement_and_high_dpi(self) -> None:
        plist = package_macos.build_info_plist("0.1.0")
        self.assertEqual(plist["CFBundleName"], "Wisp")
        self.assertEqual(plist["CFBundleExecutable"], "jotray")
        self.assertEqual(plist["CFBundleIdentifier"], "io.github.smileslove.wisp")
        self.assertEqual(plist["CFBundleShortVersionString"], "0.1.0")
        self.assertIs(plist["LSUIElement"], True)
        self.assertIs(plist["NSHighResolutionCapable"], True)

    def test_assemble_and_install_bundle_layout(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = root / "jotray"
            fake_bin.write_bytes(b"#!/bin/sh\necho ok\n")
            fake_icns = root / "AppIcon.icns"
            fake_icns.write_bytes(b"icns-placeholder")

            bundle = root / "Wisp.app"
            package_macos.assemble_bundle(fake_bin, fake_icns, "0.2.3", bundle)

            info_plist = bundle / "Contents" / "Info.plist"
            self.assertTrue(info_plist.is_file())
            parsed = plistlib.loads(info_plist.read_bytes())
            self.assertEqual(parsed["CFBundleShortVersionString"], "0.2.3")
            self.assertIs(parsed["LSUIElement"], True)
            self.assertEqual((bundle / "Contents" / "PkgInfo").read_bytes(), b"APPL????")
            self.assertTrue((bundle / "Contents" / "MacOS" / "jotray").is_file())
            self.assertTrue((bundle / "Contents" / "Resources" / "AppIcon.icns").is_file())

            install_dir = root / "Applications"
            installed = package_macos.install_bundle(bundle, install_dir)
            self.assertEqual(installed, install_dir / "Wisp.app")
            self.assertTrue((installed / "Contents" / "MacOS" / "jotray").is_file())


if __name__ == "__main__":
    unittest.main()
