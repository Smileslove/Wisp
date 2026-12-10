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
    allowed_winc = {
        "wisp-syntax": {"winc-syntax"},
        "wisp-format": {"winc-core"},
        "wisp-editor": {"winc-core"},
    }
    allowed_cpui = {
        "wisp-ui": {"cpui-render"},
    }
    allowed_limn = {
        "wisp-syntax": {"limn-hl"},
    }
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        name = package["name"]
        dependencies = {dependency["name"] for dependency in package["dependencies"]}
        winc_dependencies = {dependency for dependency in dependencies if dependency.startswith("winc-")}
        unexpected_winc = winc_dependencies - allowed_winc.get(name, set())
        if unexpected_winc:
            errors.append(
                f"{name}: unexpected direct WinC dependencies: {', '.join(sorted(unexpected_winc))}"
            )
        cpui_dependencies = {dependency for dependency in dependencies if dependency.startswith("cpui-")}
        unexpected_cpui = cpui_dependencies - allowed_cpui.get(name, set())
        if unexpected_cpui:
            errors.append(
                f"{name}: unexpected direct CPUI dependencies: {', '.join(sorted(unexpected_cpui))}"
            )
        limn_dependencies = {dependency for dependency in dependencies if dependency.startswith("limn-")}
        unexpected_limn = limn_dependencies - allowed_limn.get(name, set())
        if unexpected_limn:
            errors.append(
                f"{name}: unexpected direct limn dependencies: {', '.join(sorted(unexpected_limn))}"
            )
        if name == "wisp-ui" and dependencies & {"wisp", "wisp-core", "wisp-editor", "wisp-tools"}:
            errors.append("wisp-ui: rendering must depend on view contracts, not application/core/editor/tools crates")
        if name in {"wisp-core", "wisp-editor", "wisp-syntax", "wisp-format", "wisp-tools"} and dependencies & {"wisp", "wisp-ui"}:
            errors.append(f"{name}: domain code must not depend on application or UI crates")
        if name == "wisp-tools" and dependencies & {
            "winit",
            "tray-icon",
            "global-hotkey",
            "arboard",
            "dirs",
        }:
            errors.append("wisp-tools: pure domain tools must not depend on UI or OS integration crates")
    return errors


def source_code(text: str) -> str:
    # Preserve line numbers for useful diagnostics. Nested comments are unusual here;
    # compiling with the restricted Cargo graph is the authoritative companion check.
    text = re.sub(r"/\*.*?\*/", lambda match: "\n" * match.group().count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


WINC_FILENAME_DETECTOR = r"(?:detect_with_first_line|detect)"


def source_line(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def split_top_level_use_items(tree: str) -> list[str]:
    tree = tree.strip()
    if not (tree.startswith("{") and tree.endswith("}")):
        return [tree]
    body = tree[1:-1]
    items = []
    depth = 0
    start = 0
    for index, character in enumerate(body):
        if character == "{":
            depth += 1
        elif character == "}":
            depth = max(0, depth - 1)
        elif character == "," and depth == 0:
            items.append(body[start:index].strip())
            start = index + 1
    items.append(body[start:].strip())
    return [item for item in items if item]


def forbidden_winc_detection_references(code: str) -> list[int]:
    roots = {"winc_syntax"}
    crate_alias = re.compile(
        r"\buse\s+winc_syntax\s+as\s+(?P<alias>[A-Za-z_][A-Za-z0-9_]*)\s*;"
    )
    roots.update(match.group("alias") for match in crate_alias.finditer(code))

    base_import = re.compile(r"\buse\s+winc_syntax\s*::\s*(?P<tree>[^;]*);", re.S)
    for match in base_import.finditer(code):
        for item in split_top_level_use_items(match.group("tree")):
            alias = re.fullmatch(r"self\s+as\s+([A-Za-z_][A-Za-z0-9_]*)", item)
            if alias:
                roots.add(alias.group(1))

    references = set()
    for root in roots:
        qualified = re.compile(
            rf"\b{re.escape(root)}\s*::\s*(?P<api>{WINC_FILENAME_DETECTOR})\b",
            re.S,
        )
        references.update(match.start() for match in qualified.finditer(code))

        imports = re.compile(
            rf"\buse\s+{re.escape(root)}\s*::\s*(?P<tree>[^;]*);",
            re.S,
        )
        for match in imports.finditer(code):
            tree = match.group("tree").strip()
            if not (tree == "*" or (tree.startswith("{") and tree.endswith("}"))):
                continue
            for item in split_top_level_use_items(tree):
                if item == "*" or re.match(rf"^{WINC_FILENAME_DETECTOR}\b", item):
                    references.add(match.start())
                    break
    return sorted(references)


def check_sources(root: Path) -> list[str]:
    errors = []
    for path in sorted((root / "crates").rglob("*.rs")):
        relative = path.relative_to(root).as_posix()
        if "target" in path.relative_to(root).parts:
            continue
        code = source_code(path.read_text(encoding="utf-8"))
        backend = relative.startswith("crates/wisp-ui/src/backend/")
        ui = relative.startswith("crates/wisp-ui/")
        syntax_adapter = relative.startswith("crates/wisp-syntax/")
        format_adapter = relative.startswith("crates/wisp-format/")
        editor_adapter = relative.startswith("crates/wisp-editor/")
        model = relative == "crates/wisp/src/model.rs" or relative.startswith("crates/wisp/src/model/")
        for line_number, line in enumerate(code.splitlines(), 1):
            if re.search(r"\b(?:winc_(?:render|emoji)|cpui_(?:render|icons))\b", line) and not backend:
                errors.append(f"{relative}:{line_number}: renderer backend types/calls belong only in the UI backend")
            if re.search(r"\b(?:winc_syntax|limn_hl|limn)\b", line) and not syntax_adapter:
                errors.append(
                    f"{relative}:{line_number}: syntax backend types/calls belong only in wisp-syntax"
                )
            if re.search(r"\bwinc_core\b", line) and not (format_adapter or editor_adapter):
                errors.append(
                    f"{relative}:{line_number}: WinC core types/calls belong only in wisp-format or wisp-editor"
                )
            if ui and re.search(r"\bwisp_(?:core|editor|tools)\b", line):
                errors.append(f"{relative}:{line_number}: UI must use its own read-only view contracts")
            if model and re.search(r"\bwisp_ui\b", line):
                errors.append(f"{relative}:{line_number}: AppModel must not import UI projection types")
        if ui and re.search(
            r"\bpub(?:\s*\([^)]*\))?\s+(?:use|type)\b[^;]*\b(?:winc_(?:render|emoji)|cpui_(?:render|icons))\b",
            code,
        ):
            errors.append(f"{relative}: upstream renderer types must not be re-exported across the backend boundary")
        if syntax_adapter and re.search(
            r"\bpub(?:\s*\([^)]*\))?\s+(?:use|type)\b[^;]*\b(?:winc_(?:syntax|core)|limn_hl|limn)\b",
            code,
        ):
            errors.append(f"{relative}: upstream syntax types must stay behind the adapter boundary")
        if (format_adapter or editor_adapter) and re.search(
            r"\bpub(?:\s*\([^)]*\))?\s+(?:use|type)\b[^;]*\bwinc_core\b", code
        ):
            errors.append(f"{relative}: upstream WinC core types must stay behind the format adapter boundary")
        if syntax_adapter:
            for offset in forbidden_winc_detection_references(code):
                errors.append(
                    f"{relative}:{source_line(code, offset)}: wisp-syntax host code must not "
                    "reference winc_syntax::detect or winc_syntax::detect_with_first_line"
                )
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=args.root,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    if result.returncode:
        print(result.stderr, end="")
        return result.returncode
    errors = check_dependencies(json.loads(result.stdout)) + check_sources(args.root)
    if errors:
        print("UI architecture boundary violations:\n" + "\n".join(f"- {error}" for error in errors))
        return 1
    print(
        "Architecture boundaries verified: read-only UI contracts and narrow "
        "WinC UI/syntax/format adapters."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
