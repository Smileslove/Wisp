#!/usr/bin/env python3
"""Pin, verify, stage and explicitly apply WinC source snapshots (Python 3.11+).

No command fetches a moving branch. Import reads Git objects at a full commit ID;
verify is read-only and never regenerates the checksum manifest to hide drift.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import posixpath
import re
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_VENDOR = ROOT / "vendor/winc"
REPOSITORY = "https://github.com/DEEIX-AI/Winc"
REVIEWED_REVISION = "f0e1e8558492a3c50eb7578c64d56eadef87e405"
REVIEWED_LICENSE = "GPL-3.0-or-later"
LEGACY_REVISION = "d970d730568255b6fa55ad4e987540fe317bf66d"
LEGACY_LICENSE = "Apache-2.0"
CRATES = ("winc-core", "winc-syntax", "winc-emoji")
LEGACY_CRATES = ("winc-core", "winc-syntax", "winc-emoji")
KNOWN_CRATE_POLICIES = (CRATES,)
# Trust anchor for the reviewed Apache-2.0 snapshot that preceded upgrading
# vendored WinC crates to GPL-3.0-or-later.
LEGACY_MANIFEST_SHA256 = None
LICENSES = ("LICENSE", "NOTICE")
MANIFEST = "UPSTREAM.json"
WORKSPACE_SOURCE = "UPSTREAM_WORKSPACE.toml"
GENERATED = ("Cargo.toml", WORKSPACE_SOURCE, MANIFEST)


class VendorError(RuntimeError):
    """A provenance, path or source policy check failed."""


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def safe_path(value: str) -> PurePosixPath:
    path = PurePosixPath(value)
    if not value or path.is_absolute() or str(path) != value or ".." in path.parts or "\\" in value:
        raise VendorError(f"Unsafe snapshot path: {value!r}")
    return path


def git(source: Path, *arguments: str) -> bytes:
    result = subprocess.run(["git", "-C", str(source), *arguments], capture_output=True)
    if result.returncode:
        raise VendorError(result.stderr.decode(errors="replace").strip())
    return result.stdout


def pinned_commit(source: Path, revision: str) -> str:
    if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", revision):
        raise VendorError("--revision must be a full lowercase commit hash, not a branch or tag")
    resolved = git(source, "rev-parse", "--verify", "--end-of-options", revision + "^{commit}").decode().strip()
    if resolved != revision:
        raise VendorError("Revision does not identify the requested commit directly")
    return resolved


def source_snapshot(source: Path, revision: str, crates=CRATES) -> tuple[dict[str, bytes], bytes]:
    pinned_commit(source, revision)
    prefixes = [*(f"crates/{crate}" for crate in crates), *LICENSES]
    records = git(source, "ls-tree", "-rz", revision, "--", *prefixes).split(b"\0")
    files = {}
    for record in filter(None, records):
        metadata, encoded_path = record.split(b"\t", 1)
        mode, kind, _ = metadata.decode().split()
        name = encoded_path.decode("utf-8")
        safe_path(name)
        if kind != "blob" or mode != "100644":
            raise VendorError(f"Executable files/symlinks/submodules require an import-policy review: {name}")
        files[name] = git(source, "show", f"{revision}:{name}")
    required = {*LICENSES, *(f"crates/{crate}/Cargo.toml" for crate in crates)}
    if not required <= files.keys():
        raise VendorError(f"Missing required upstream files: {sorted(required - files.keys())}")
    return files, git(source, "show", f"{revision}:Cargo.toml")


def dependency_tables(manifest: dict):
    for owner in (manifest, *manifest.get("target", {}).values()):
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            yield from owner.get(section, {}).items()


def check_dependency_path(path: str, relative_to: str, crates):
    normalized = posixpath.normpath(posixpath.join(relative_to, path))
    if normalized not in {f"crates/{crate}" for crate in crates}:
        raise VendorError(
            f"New internal/path dependency {path!r} requires an explicit import-policy review; "
            f"currently imported crates: {', '.join(crates)}"
        )


def toml_key(key: str) -> str:
    return key if re.fullmatch(r"[A-Za-z0-9_-]+", key) else json.dumps(key, ensure_ascii=False)


def toml_value(value) -> str:
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return str(value)
    if isinstance(value, list):
        return "[" + ", ".join(toml_value(item) for item in value) + "]"
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{toml_key(key)} = {toml_value(item)}" for key, item in sorted(value.items())) + " }"
    raise VendorError(f"Unsupported upstream Cargo value: {value!r}")


def minimal_workspace(
    files: dict[str, bytes],
    upstream: bytes,
    crates=CRATES,
    expected_license: str = REVIEWED_LICENSE,
) -> bytes:
    original = tomllib.loads(upstream.decode())
    if original.get("patch") or original.get("replace"):
        raise VendorError("Upstream patch/replace sections need an explicit workspace-policy review")
    workspace = original["workspace"]
    if workspace.get("package", {}).get("license") != expected_license:
        raise VendorError("Upstream license changed; review the import and attribution policy")
    inherited = set()
    for crate in crates:
        manifest = tomllib.loads(files[f"crates/{crate}/Cargo.toml"].decode())
        for name, dependency in dependency_tables(manifest):
            if isinstance(dependency, dict):
                if dependency.get("workspace"):
                    inherited.add(name)
                if "path" in dependency:
                    check_dependency_path(dependency["path"], f"crates/{crate}", crates)
    dependencies = {}
    for name in sorted(inherited):
        if name not in workspace.get("dependencies", {}):
            raise VendorError(f"Missing upstream workspace dependency: {name}")
        dependencies[name] = workspace["dependencies"][name]
        if isinstance(dependencies[name], dict) and "path" in dependencies[name]:
            check_dependency_path(dependencies[name]["path"], ".", crates)

    sections = [
        ("workspace", {"resolver": workspace.get("resolver", "3"), "members": [f"crates/{crate}" for crate in crates]}),
        ("workspace.package", workspace.get("package", {})),
        ("workspace.dependencies", dependencies),
        *((f"workspace.lints.{toml_key(group)}", rules) for group, rules in sorted(workspace.get("lints", {}).items())),
    ]
    # Keep this historical product name: the header is part of the pinned snapshot
    # bytes and must stay stable when the host application is renamed.
    lines = ["# Generated by scripts/winc_vendor.py from the pinned upstream workspace.",
             "# Only imported crates and their inherited dependencies are included.",
             "# Upstream build profiles/toolchain are not applied to Fleek."]
    for section, values in sections:
        lines.extend(("", f"[{section}]"))
        lines.extend(f"{toml_key(key)} = {toml_value(value)}" for key, value in sorted(values.items()))
    return ("\n".join(lines) + "\n").encode()


def snapshot_payload(
    source: Path,
    revision: str,
    crates=CRATES,
    expected_license: str = REVIEWED_LICENSE,
) -> dict[str, bytes]:
    files, upstream = source_snapshot(source, revision, crates)
    workspace = minimal_workspace(files, upstream, crates, expected_license)
    manifest = {
        "schema_version": 1,
        "repository": REPOSITORY,
        "revision": revision,
        "license": expected_license,
        "imported_crates": list(crates),
        "source_files": {name: digest(data) for name, data in sorted(files.items())},
        "upstream_workspace_sha256": digest(upstream),
        "generated_workspace_sha256": digest(workspace),
        "workspace_policy": "upstream package/lints and inherited dependency closure; no upstream profiles or toolchain",
    }
    return {**files, WORKSPACE_SOURCE: upstream, "Cargo.toml": workspace,
            MANIFEST: (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode()}


def actual_files(directory: Path) -> set[str]:
    if directory.is_symlink():
        raise VendorError(f"Snapshot root cannot be a symlink: {directory}")
    result = set()
    for parent, directories, filenames in os.walk(directory):
        if Path(parent) == directory:
            directories[:] = [name for name in directories if name != "target"]
        for name in [*directories, *filenames]:
            if (Path(parent) / name).is_symlink():
                raise VendorError(f"Snapshot contains symlink: {Path(parent) / name}")
        for name in filenames:
            relative = (Path(parent) / name).relative_to(directory).as_posix()
            if relative != "Cargo.lock":
                result.add(relative)
    return result


def _verify(
    vendor: Path,
    source: Path | None,
    revision: str | None,
    expected_crates,
    required_revision: str | None = None,
    manifest_sha256: str | None = None,
    expected_license: str = REVIEWED_LICENSE,
) -> dict:
    if (source is None) != (revision is None):
        raise VendorError("--source and --revision must be supplied together")
    vendor = vendor.absolute()
    manifest_bytes = (vendor / MANIFEST).read_bytes()
    if manifest_sha256 is not None and digest(manifest_bytes) != manifest_sha256:
        raise VendorError("Legacy snapshot manifest does not match the reviewed migration source")
    manifest = json.loads(manifest_bytes)
    if manifest.get("schema_version") != 1 or manifest.get("repository") != REPOSITORY:
        raise VendorError("Unsupported snapshot schema or repository")
    if manifest.get("license") != expected_license:
        raise VendorError("Snapshot license does not match the reviewed import policy")
    imported_crates = tuple(manifest.get("imported_crates", ()))
    if imported_crates != tuple(expected_crates):
        raise VendorError("Imported-crate policy changed; review the importer before applying")
    if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", manifest.get("revision", "")):
        raise VendorError("Snapshot is not pinned to a full commit")
    if required_revision is not None and manifest["revision"] != required_revision:
        raise VendorError("Legacy snapshot is not the reviewed migration revision")
    hashes = manifest["source_files"]
    if not isinstance(hashes, dict):
        raise VendorError("source_files must be a path-to-SHA256 mapping")
    for name, expected_hash in hashes.items():
        safe_path(name)
        if name not in LICENSES and not any(
            name.startswith(f"crates/{crate}/") for crate in imported_crates
        ):
            raise VendorError(f"File is outside the selected source scope: {name}")
        if not re.fullmatch(r"[0-9a-f]{64}", expected_hash):
            raise VendorError(f"Invalid SHA256 for {name}")
    required = {*LICENSES, *(f"crates/{crate}/Cargo.toml" for crate in imported_crates)}
    if not required <= hashes.keys():
        raise VendorError("Snapshot manifest omits a required source file")
    expected = set(hashes) | set(GENERATED)
    actual = actual_files(vendor)
    if expected != actual:
        raise VendorError(f"Snapshot paths differ: missing={sorted(expected-actual)}, extra={sorted(actual-expected)}")
    for name, expected_hash in hashes.items():
        if digest((vendor / name).read_bytes()) != expected_hash:
            raise VendorError(f"Source drift: {name}; verify never accepts changed hashes automatically")
    upstream = (vendor / WORKSPACE_SOURCE).read_bytes()
    if digest(upstream) != manifest["upstream_workspace_sha256"]:
        raise VendorError("Recorded upstream workspace has drifted")
    workspace = (vendor / "Cargo.toml").read_bytes()
    if digest(workspace) != manifest["generated_workspace_sha256"]:
        raise VendorError("Local workspace has drifted")
    sources = {name: (vendor / name).read_bytes() for name in hashes}
    if minimal_workspace(sources, upstream, imported_crates, expected_license) != workspace:
        raise VendorError("Local workspace no longer follows the reviewed dependency policy")
    if source is not None:
        if manifest["revision"] != revision:
            raise VendorError("Requested revision does not match the snapshot manifest")
        origin, origin_workspace = source_snapshot(source, revision, imported_crates)
        if origin.keys() != sources.keys() or any(origin[name] != sources[name] for name in origin):
            raise VendorError("Snapshot differs from the pinned Git source tree")
        if origin_workspace != upstream:
            raise VendorError("Upstream workspace differs from the pinned Git object")
    return manifest


def verify(vendor: Path, source: Path | None = None, revision: str | None = None) -> dict:
    """Verify a complete current-policy snapshot (all three reviewed crates)."""
    return _verify(vendor, source, revision, CRATES)


def verify_legacy_for_migration(vendor: Path) -> dict:
    """Verify only the exact reviewed predecessor snapshot eligible for migration."""
    return _verify(
        vendor,
        None,
        None,
        LEGACY_CRATES,
        required_revision=LEGACY_REVISION,
        manifest_sha256=LEGACY_MANIFEST_SHA256,
        expected_license=LEGACY_LICENSE,
    )


def verify_current_for_apply(vendor: Path) -> dict:
    """Verify a current snapshot, or the single reviewed predecessor snapshot."""
    try:
        return verify(vendor)
    except VendorError as current_error:
        try:
            return verify_legacy_for_migration(vendor)
        except VendorError as legacy_error:
            raise VendorError(
                f"Current snapshot failed verification ({current_error}); "
                f"legacy migration verification also failed ({legacy_error})"
            ) from legacy_error


def stage(
    source: Path,
    revision: str,
    destination: Path,
    crates=CRATES,
    expected_license: str = REVIEWED_LICENSE,
) -> dict:
    if tuple(crates) not in KNOWN_CRATE_POLICIES:
        raise VendorError("Imported-crate policy changed; review the importer before staging")
    payload = snapshot_payload(source, revision, tuple(crates), expected_license)
    destination = destination.absolute()
    if destination.is_symlink() or (destination.exists() and any(destination.iterdir())):
        raise VendorError(f"Refusing to overwrite a nonempty/symlink candidate: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    temporary = Path(tempfile.mkdtemp(prefix=".winc-candidate-", dir=destination.parent))
    try:
        for name, data in payload.items():
            path = temporary / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        manifest = _verify(temporary, source, revision, tuple(crates), expected_license=expected_license)
        if destination.exists():
            destination.rmdir()
        os.replace(temporary, destination)
        return manifest
    finally:
        if temporary.exists():
            shutil.rmtree(temporary)


def apply(candidate: Path, vendor: Path, backup_dir: Path) -> Path:
    candidate, vendor = candidate.absolute(), vendor.absolute()
    candidate_manifest = verify(candidate)
    current_manifest = verify_current_for_apply(vendor)
    # Resolve aliases/parent components after verification has rejected root
    # symlinks, so two spellings of one directory cannot bypass overlap checks.
    candidate, vendor = candidate.resolve(), vendor.resolve()
    if candidate == vendor or candidate.is_relative_to(vendor) or vendor.is_relative_to(candidate):
        raise VendorError("Candidate and vendor directories must not overlap")
    backup_dir = backup_dir.resolve()
    if any(backup_dir == snapshot or backup_dir.is_relative_to(snapshot) for snapshot in (vendor, candidate)):
        raise VendorError("Backup directory must be outside the vendor and candidate snapshots")
    backup_dir.mkdir(parents=True, exist_ok=True)
    name = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ") + "-" + current_manifest["revision"][:12]
    backup = backup_dir / name
    temporary = Path(tempfile.mkdtemp(prefix=".winc-apply-", dir=vendor.parent))
    try:
        for name in [*candidate_manifest["source_files"], *GENERATED]:
            target = temporary / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(candidate / name, target)
        verify(temporary)
        # Re-check after staging, before moving anything out of the current snapshot.
        if verify_current_for_apply(vendor) != current_manifest:
            raise VendorError("Current snapshot changed while preparing the replacement")
        os.replace(vendor, backup)
        try:
            os.replace(temporary, vendor)
        except BaseException:
            os.replace(backup, vendor)
            raise
        return backup
    finally:
        if temporary.exists():
            shutil.rmtree(temporary)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    check = sub.add_parser("verify", help="read-only path/hash/policy verification")
    check.add_argument("--vendor", type=Path, default=DEFAULT_VENDOR)
    check.add_argument("--source", type=Path)
    check.add_argument("--revision")
    prepare = sub.add_parser("import", help="prepare a candidate without changing current vendor")
    prepare.add_argument("--source", type=Path, required=True)
    prepare.add_argument("--revision", required=True)
    prepare.add_argument("--destination", type=Path)
    promote = sub.add_parser("apply", help="verify, back up, and explicitly replace current vendor")
    promote.add_argument("--candidate", type=Path, required=True)
    promote.add_argument("--vendor", type=Path, default=DEFAULT_VENDOR)
    promote.add_argument("--backup-dir", type=Path, default=ROOT / ".codex/backups/winc")
    args = parser.parse_args()
    try:
        if args.command == "verify":
            record = verify(args.vendor, args.source, args.revision)
            print(f"Verified {len(record['source_files'])} source/license files at {record['revision']}")
        elif args.command == "import":
            # Validate before using a revision as a path component.
            pinned_commit(args.source, args.revision)
            destination = args.destination or ROOT / ".codex/winc-candidates" / args.revision
            record = stage(args.source, args.revision, destination)
            print(f"Staged {len(record['source_files'])} source/license files at {destination}")
            if (DEFAULT_VENDOR / MANIFEST).exists():
                current = verify_current_for_apply(DEFAULT_VENDOR)
                changed = current["generated_workspace_sha256"] != record["generated_workspace_sha256"]
                print(f"Inherited dependency/workspace changes: {'YES — review Cargo.toml diff' if changed else 'none'}")
            print("Current vendor was not changed. Review the candidate and run compatibility checks before apply.")
        else:
            backup = apply(args.candidate, args.vendor, args.backup_dir)
            print(f"Applied candidate. Previous snapshot retained at {backup}")
        return 0
    except (VendorError, OSError, ValueError, KeyError) as error:
        print(f"WinC snapshot error: {error}", file=__import__("sys").stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
