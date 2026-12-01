#!/usr/bin/env python3
"""Check Cargo dependency boundaries and direct Rust imports for the native UI.

This is an architecture regression check, not a Rust parser or a security sandbox.
Run alongside compiler, API contract and integration tests.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def check_dependencies(metadata: dict) -> list[str]:
    errors = []
    members = set(metadata["workspace_members"])
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        name = package["name"]
        dependencies = {dependency["name"] for dependency in package["dependencies"]}
        if name != "jotray-ui" and any(dependency.startswith("winc-") for dependency in dependencies):
            errors.append(f"{name}: only jotray-ui may depend directly on a WinC crate")
        if name == "jotray-ui" and dependencies & {"jotray", "jotray-core", "jotray-editor"}:
            errors.append("jotray-ui: rendering must depend on view contracts, not application/core/editor crates")
        if name in {"jotray-core", "jotray-editor", "jotray-syntax"} and dependencies & {"jotray", "jotray-ui"}:
            errors.append(f"{name}: domain code must not depend on application or UI crates")
    return errors


def source_code(text: str) -> str:
    # Preserve line numbers for useful diagnostics. Nested comments are unusual here;
    # compiling with the restricted Cargo graph is the authoritative companion check.
    text = re.sub(r"/\*.*?\*/", lambda match: "\n" * match.group().count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def check_sources(root: Path) -> list[str]:
    errors = []
    for path in sorted((root / "crates").rglob("*.rs")):
        relative = path.relative_to(root).as_posix()
        if "target" in path.relative_to(root).parts:
            continue
        code = source_code(path.read_text())
        backend = relative.startswith("crates/jotray-ui/src/backend/")
        ui = relative.startswith("crates/jotray-ui/")
        model = relative == "crates/jotray/src/model.rs" or relative.startswith("crates/jotray/src/model/")
        for line_number, line in enumerate(code.splitlines(), 1):
            if re.search(r"\bwinc_(?:render|emoji)\b", line) and not backend:
                errors.append(f"{relative}:{line_number}: WinC types/calls belong only in the UI backend")
            if ui and re.search(r"\bjotray_(?:core|editor)\b", line):
                errors.append(f"{relative}:{line_number}: UI must use its own read-only view contracts")
            if model and re.search(r"\bjotray_ui\b", line):
                errors.append(f"{relative}:{line_number}: AppModel must not import UI projection types")
        if ui and re.search(r"\bpub(?:\s*\([^)]*\))?\s+(?:use|type)\b[^;]*\bwinc_(?:render|emoji)\b", code):
            errors.append(f"{relative}: upstream WinC types must not be re-exported across the backend boundary")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=args.root, capture_output=True, text=True,
    )
    if result.returncode:
        print(result.stderr, end="")
        return result.returncode
    errors = check_dependencies(json.loads(result.stdout)) + check_sources(args.root)
    if errors:
        print("UI architecture boundary violations:\n" + "\n".join(f"- {error}" for error in errors))
        return 1
    print("UI boundaries verified: read-only contracts, domain independence, WinC backend isolation.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
