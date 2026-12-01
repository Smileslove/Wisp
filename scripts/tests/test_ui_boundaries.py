"""Negative examples ensure architecture checks reject accidental coupling."""
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_ui_boundaries as boundaries


class BoundaryTests(unittest.TestCase):
    def test_cargo_check_includes_renamed_or_dev_dependencies(self):
        packages = [
            {"id": "ui", "name": "jotray-ui", "dependencies": [{"name": "jotray-core", "kind": "dev"}]},
            {"id": "app", "name": "jotray", "dependencies": [{"name": "winc-render", "rename": "renderer"}]},
            {"id": "core", "name": "jotray-core", "dependencies": [{"name": "jotray-ui"}]},
        ]
        self.assertEqual(len(boundaries.check_dependencies({"workspace_members": ["ui", "app", "core"], "packages": packages})), 3)

    def test_only_narrow_winc_adapter_dependencies_are_allowed(self):
        packages = [
            {"id": "ui", "name": "jotray-ui", "dependencies": [{"name": "winc-render"}]},
            {"id": "syntax", "name": "jotray-syntax", "dependencies": [{"name": "winc-syntax"}]},
            {"id": "format", "name": "jotray-format", "dependencies": [{"name": "winc-core"}]},
        ]
        metadata = {"workspace_members": ["ui", "syntax", "format"], "packages": packages}
        self.assertEqual(boundaries.check_dependencies(metadata), [])

        packages[2]["dependencies"].append({"name": "jotray-ui"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[2]["dependencies"].pop()

        packages[1]["dependencies"].append({"name": "winc-core"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)

    def test_source_imports_and_public_reexports_are_guarded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            examples = {
                "crates/jotray-ui/src/backend/renderer.rs": "use winc_render::Renderer;\n",
                "crates/jotray-ui/src/components/editor.rs": "use jotray_editor::Editor;\n",
                "crates/jotray/src/model.rs": "use jotray_ui::ShellView;\n",
                "crates/jotray/examples/render.rs": "use winc_render::Renderer;\n",
                "crates/jotray/src/syntax.rs": "use winc_syntax::Token;\n",
                "crates/jotray/src/format.rs": "use winc_core::Change;\n",
                "crates/jotray-syntax/src/adapter.rs": "use winc_syntax::Token;\n",
                "crates/jotray-format/src/adapter.rs": "use winc_core::Change;\n",
            }
            for name, source in examples.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source)
            self.assertEqual(len(boundaries.check_sources(root)), 5)
            (root / "crates/jotray-ui/src/backend/renderer.rs").write_text("pub use winc_render::Renderer;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 6)
            (root / "crates/jotray-ui/src/backend/renderer.rs").write_text("pub(crate) use winc_render::Color;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 6)
            (root / "crates/jotray-syntax/src/adapter.rs").write_text(
                "pub use winc_syntax::Token;\n"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 7)
            (root / "crates/jotray-format/src/adapter.rs").write_text(
                "pub use winc_core::Change;\n"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 8)

    def test_host_syntax_allows_content_and_detector_methods_but_ignores_vendor(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            host = root / "crates/jotray-syntax/src/detector.rs"
            host.parent.mkdir(parents=True, exist_ok=True)

            host.write_text(
                "use winc_syntax::{detect_content, detector::*};\n"
                "pub fn allowed(detector: &LanguageDetector) {\n"
                "    winc_syntax::detect_content(\"fn main() {}\");\n"
                "    LanguageDetector::detect(detector, \"fn main() {}\");\n"
                "    detector.detect(\"fn main() {}\");\n"
                "}\n"
            )
            vendor = root / "vendor/winc/crates/winc-syntax/src/lib.rs"
            vendor.parent.mkdir(parents=True, exist_ok=True)
            vendor.write_text(
                "pub fn allowed() {\n"
                "    winc_syntax::detect(\"README.md\");\n"
                "    winc_syntax::detect_with_first_line(\"README.md\", \"\");\n"
                "}\n"
            )
            self.assertEqual(boundaries.check_sources(root), [])

    def test_host_syntax_rejects_every_upstream_filename_detection_reference(self):
        fixtures = {
            "qualified": (
                "pub fn forbidden() { winc_syntax::detect(\"README.md\"); }\n",
                1,
            ),
            "qualified_multiline": (
                "pub fn forbidden() {\n"
                "    winc_syntax\n"
                "        ::\n"
                "        detect_with_first_line(\"README.md\", \"\");\n"
                "}\n",
                2,
            ),
            "direct_import": (
                "use winc_syntax::detect;\n"
                "pub fn forbidden() { detect(\"README.md\"); }\n",
                1,
            ),
            "grouped_import": (
                "use winc_syntax::{Language, detect};\n"
                "pub fn forbidden() { detect(\"README.md\"); }\n",
                1,
            ),
            "grouped_alias": (
                "use winc_syntax::{\n"
                "    detect_with_first_line as infer_file,\n"
                "    Language,\n"
                "};\n"
                "pub fn forbidden() { infer_file(\"README.md\", \"\"); }\n",
                1,
            ),
            "wildcard_import": (
                "use winc_syntax::*;\n"
                "pub fn forbidden() { detect(\"README.md\"); }\n",
                1,
            ),
            "crate_alias": (
                "use winc_syntax as syntax;\n"
                "pub fn forbidden() { syntax::detect(\"README.md\"); }\n",
                2,
            ),
        }
        for name, (source, expected_line) in fixtures.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                host = root / "crates/jotray-syntax/src/detector.rs"
                host.parent.mkdir(parents=True, exist_ok=True)
                host.write_text(source)

                errors = boundaries.check_sources(root)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn(
                    f"crates/jotray-syntax/src/detector.rs:{expected_line}:",
                    errors[0],
                )
                self.assertIn("must not reference winc_syntax::detect", errors[0])


if __name__ == "__main__":
    unittest.main()
