"""Regression tests for upgrade safety; all Git writes use temporary fixture repos."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import winc_vendor as vendor


WORKSPACE = '''[workspace]
resolver = "3"
members = ["crates/*"]
[workspace.package]
edition = "2024"
license = "GPL-3.0-or-later"
[workspace.dependencies]
winc-emoji = { path = "crates/winc-emoji" }
winc-core = { path = "crates/winc-core" }
winc-syntax = { path = "crates/winc-syntax" }
ropey = "1.6"
unicode-segmentation = "1.12"
unicode-width = "0.2"
winit = "0.30"
unrelated = "9"
[workspace.lints.rust]
unsafe_code = "deny"
'''


class VendorTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.source = self.root / "source"
        self.source.mkdir()
        self.run_git("init", "-q")
        (self.source / "Cargo.toml").write_text(WORKSPACE)
        for name in vendor.LICENSES:
            (self.source / name).write_text("GPL-3.0-or-later fixture\n")
        for crate in sorted(set(vendor.CRATES) | set(vendor.LEGACY_CRATES)):
            directory = self.source / "crates" / crate
            (directory / "src").mkdir(parents=True)
            manifest = f'[package]\nname = "{crate}"\nedition.workspace = true\nlicense.workspace = true\n'
            if crate == "winc-core":
                manifest += (
                    '[dependencies]\n'
                    'winc-emoji.workspace = true\n'
                    'ropey.workspace = true\n'
                    'unicode-segmentation.workspace = true\n'
                    'unicode-width.workspace = true\n'
                )
            elif crate == "winc-syntax":
                manifest += '[dependencies]\nwinc-core.workspace = true\nropey.workspace = true\n'
            elif crate == "winc-render":
                manifest += '[dependencies]\nwinc-emoji.workspace = true\nwinit.workspace = true\n'
            (directory / "Cargo.toml").write_text(manifest)
            (directory / "src/lib.rs").write_text("pub fn original() {}\n")
        self.revision = self.commit()
        self.current = self.root / "vendor"
        vendor.stage(self.source, self.revision, self.current)

    def run_git(self, *arguments):
        return subprocess.check_output(
            ["git", "-C", str(self.source), "-c", "user.name=Fixture", "-c",
             "user.email=fixture@example.invalid", *arguments], stderr=subprocess.STDOUT,
        )

    def commit(self):
        self.run_git("add", "-A")
        self.run_git("commit", "-qm", "fixture")
        return self.run_git("rev-parse", "HEAD").decode().strip()

    def test_verify_detects_drift_without_rewriting_manifest(self):
        manifest = (self.current / vendor.MANIFEST).read_bytes()
        (self.current / "crates/winc-core/src/lib.rs").write_text("local edit\n")
        with self.assertRaisesRegex(vendor.VendorError, "Source drift"):
            vendor.verify(self.current)
        self.assertEqual((self.current / vendor.MANIFEST).read_bytes(), manifest)

    def test_verify_rejects_added_and_missing_source_but_allows_build_output(self):
        (self.current / "target/debug").mkdir(parents=True)
        (self.current / "target/debug/temporary").write_text("build artifact")
        (self.current / "Cargo.lock").write_text("generated")
        vendor.verify(self.current)
        extra = self.current / "crates/winc-core/src/extra.rs"
        extra.write_text("new source")
        with self.assertRaisesRegex(vendor.VendorError, "paths differ"):
            vendor.verify(self.current)
        extra.unlink()
        (self.current / "NOTICE").unlink()
        with self.assertRaisesRegex(vendor.VendorError, "paths differ"):
            vendor.verify(self.current)

    def test_import_reads_commit_objects_and_minimal_dependency_closure(self):
        (self.source / "crates/winc-core/src/lib.rs").write_text("uncommitted edit")
        candidate = self.root / "candidate"
        vendor.stage(self.source, self.revision, candidate)
        self.assertEqual((candidate / "crates/winc-core/src/lib.rs").read_text(), "pub fn original() {}\n")
        self.assertNotIn("unrelated", (candidate / "Cargo.toml").read_text())
        workspace = (candidate / "Cargo.toml").read_text()
        self.assertIn('"crates/winc-core"', workspace)
        self.assertIn('"crates/winc-syntax"', workspace)
        self.assertIn('winc-core = { path = "crates/winc-core" }', workspace)
        self.assertIn('ropey = "1.6"', workspace)
        vendor.verify(candidate, self.source, self.revision)
        with self.assertRaisesRegex(vendor.VendorError, "nonempty"):
            vendor.stage(self.source, self.revision, candidate)
        with self.assertRaisesRegex(vendor.VendorError, "full lowercase commit"):
            vendor.pinned_commit(self.source, "HEAD")

    def test_new_internal_dependency_requires_policy_review(self):
        path = self.source / "crates/winc-core/Cargo.toml"
        path.write_text(path.read_text() + "new-internal.workspace = true\n")
        root_manifest = self.source / "Cargo.toml"
        root_manifest.write_text(WORKSPACE.replace('unrelated = "9"', 'new-internal = { path = "crates/new-internal" }'))
        revision = self.commit()
        with self.assertRaisesRegex(vendor.VendorError, "import-policy review"):
            vendor.stage(self.source, revision, self.root / "candidate")
        vendor.verify(self.current, self.source, self.revision)

    def test_executable_source_requires_policy_review(self):
        self.run_git("update-index", "--chmod=+x", "crates/winc-core/src/lib.rs")
        self.run_git("commit", "-qm", "executable fixture")
        revision = self.run_git("rev-parse", "HEAD").decode().strip()
        with self.assertRaisesRegex(vendor.VendorError, "Executable files"):
            vendor.stage(self.source, revision, self.root / "candidate")

    def test_apply_preserves_backup_and_can_roll_back(self):
        (self.source / "crates/winc-core/src/lib.rs").write_text("pub fn updated() {}\n")
        new_revision = self.commit()
        candidate = self.root / "candidate"
        vendor.stage(self.source, new_revision, candidate)
        (candidate / "target").mkdir()
        (candidate / "target/artifact").write_text("not copied")
        backup = vendor.apply(candidate, self.current, self.root / "backups")
        self.assertEqual(vendor.verify(self.current)["revision"], new_revision)
        self.assertEqual(vendor.verify(backup)["revision"], self.revision)
        self.assertFalse((self.current / "target").exists())
        vendor.apply(backup, self.current, self.root / "backups")
        self.assertEqual(vendor.verify(self.current)["revision"], self.revision)

    def test_apply_can_migrate_a_known_legacy_crate_policy(self):
        (self.source / "Cargo.toml").write_text(WORKSPACE.replace("GPL-3.0-or-later", "Apache-2.0"))
        legacy_rev = self.commit()
        legacy = self.root / "legacy"
        vendor.stage(self.source, legacy_rev, legacy, vendor.LEGACY_CRATES, expected_license="Apache-2.0")
        (self.source / "Cargo.toml").write_text(WORKSPACE)
        new_rev = self.commit()
        candidate = self.root / "candidate"
        vendor.stage(self.source, new_rev, candidate)

        legacy_manifest_hash = vendor.digest((legacy / vendor.MANIFEST).read_bytes())
        with (
            patch.object(vendor, "LEGACY_REVISION", legacy_rev),
            patch.object(vendor, "LEGACY_MANIFEST_SHA256", legacy_manifest_hash),
        ):
            backup = vendor.apply(candidate, legacy, self.root / "backups")

        self.assertEqual(vendor.verify(legacy)["imported_crates"], list(vendor.CRATES))
        self.assertEqual(vendor.verify(legacy)["license"], "GPL-3.0-or-later")
        with self.assertRaisesRegex(vendor.VendorError, "Snapshot license"):
            vendor.verify(backup)

    def test_legacy_migration_rejects_an_unreviewed_manifest(self):
        (self.source / "Cargo.toml").write_text(WORKSPACE.replace("GPL-3.0-or-later", "Apache-2.0"))
        legacy_rev = self.commit()
        legacy = self.root / "legacy"
        vendor.stage(self.source, legacy_rev, legacy, vendor.LEGACY_CRATES, expected_license="Apache-2.0")
        reviewed_hash = vendor.digest((legacy / vendor.MANIFEST).read_bytes())
        record = json.loads((legacy / vendor.MANIFEST).read_text())
        record["workspace_policy"] = "unreviewed"
        (legacy / vendor.MANIFEST).write_text(json.dumps(record))

        with (
            patch.object(vendor, "LEGACY_REVISION", legacy_rev),
            patch.object(vendor, "LEGACY_MANIFEST_SHA256", reviewed_hash),
            self.assertRaisesRegex(vendor.VendorError, "reviewed migration source"),
        ):
            vendor.verify_legacy_for_migration(legacy)

    def test_apply_refuses_local_source_edits(self):
        candidate = self.root / "candidate"
        vendor.stage(self.source, self.revision, candidate)
        edited = self.current / "crates/winc-core/src/lib.rs"
        edited.write_text("user edit")
        with self.assertRaisesRegex(vendor.VendorError, "Source drift"):
            vendor.apply(candidate, self.current, self.root / "backups")
        self.assertEqual(edited.read_text(), "user edit")
        self.assertFalse((self.root / "backups").exists())

    def test_apply_rejects_aliased_or_nested_snapshot_destinations(self):
        candidate = self.root / "candidate"
        vendor.stage(self.source, self.revision, candidate)
        alias = self.current / "crates/../.." / self.current.name
        with self.assertRaisesRegex(vendor.VendorError, "must not overlap"):
            vendor.apply(alias, self.current, self.root / "backups")
        for backup in (candidate / "backups", self.current / "backups"):
            with self.assertRaisesRegex(vendor.VendorError, "outside"):
                vendor.apply(candidate, self.current, backup)
            self.assertFalse(backup.exists())
        vendor.verify(self.current, self.source, self.revision)
        vendor.verify(candidate, self.source, self.revision)

    def test_failed_promotion_restores_previous_snapshot(self):
        candidate = self.root / "candidate"
        vendor.stage(self.source, self.revision, candidate)
        replace = vendor.os.replace

        def fail_new_snapshot(source, destination):
            if Path(source).name.startswith(".winc-apply-") and Path(destination) == self.current.resolve():
                raise OSError("injected promotion failure")
            replace(source, destination)

        with patch.object(vendor.os, "replace", side_effect=fail_new_snapshot):
            with self.assertRaisesRegex(OSError, "injected"):
                vendor.apply(candidate, self.current, self.root / "backups")
        vendor.verify(self.current, self.source, self.revision)
        self.assertFalse(list(self.root.glob(".winc-apply-*")))

    def test_checked_in_snapshot_uses_reviewed_revision_and_crates(self):
        manifest = vendor.verify(vendor.DEFAULT_VENDOR)
        self.assertEqual(manifest["revision"], vendor.REVIEWED_REVISION)
        self.assertEqual(manifest["imported_crates"], list(vendor.CRATES))


if __name__ == "__main__":
    unittest.main()
