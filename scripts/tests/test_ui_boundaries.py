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
            {"id": "ui", "name": "wisp-ui", "dependencies": [{"name": "wisp-core", "kind": "dev"}]},
            {"id": "app", "name": "wisp", "dependencies": [{"name": "winc-render", "rename": "renderer"}]},
            {"id": "core", "name": "wisp-core", "dependencies": [{"name": "wisp-ui"}]},
        ]
        self.assertEqual(len(boundaries.check_dependencies({"workspace_members": ["ui", "app", "core"], "packages": packages})), 3)

    def test_only_narrow_winc_adapter_dependencies_are_allowed(self):
        packages = [
            {"id": "ui", "name": "wisp-ui", "dependencies": [{"name": "cpui-render"}]},
            {
                "id": "syntax",
                "name": "wisp-syntax",
                "dependencies": [{"name": "winc-syntax"}, {"name": "limn-hl"}],
            },
            {"id": "format", "name": "wisp-format", "dependencies": [{"name": "winc-core"}]},
        ]
        metadata = {"workspace_members": ["ui", "syntax", "format"], "packages": packages}
        self.assertEqual(boundaries.check_dependencies(metadata), [])

        packages[0]["dependencies"].append({"name": "winc-render"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[0]["dependencies"].pop()

        packages[2]["dependencies"].append({"name": "cpui-render"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[2]["dependencies"].pop()

        packages[2]["dependencies"].append({"name": "limn-hl"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[2]["dependencies"].pop()

        packages[2]["dependencies"].append({"name": "wisp-ui"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[2]["dependencies"].pop()

        packages[1]["dependencies"].append({"name": "winc-core"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)

    def test_wisp_tools_stays_pure_domain_and_isolated_from_ui(self):
        packages = [
            {"id": "tools", "name": "wisp-tools", "dependencies": [{"name": "wisp-editor"}, {"name": "wisp-syntax"}]},
            {"id": "ui", "name": "wisp-ui", "dependencies": [{"name": "wisp-syntax"}]},
        ]
        metadata = {"workspace_members": ["tools", "ui"], "packages": packages}
        self.assertEqual(boundaries.check_dependencies(metadata), [])

        packages[0]["dependencies"].append({"name": "winit"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[0]["dependencies"].pop()

        packages[0]["dependencies"].append({"name": "wisp-ui"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)
        packages[0]["dependencies"].pop()

        packages[1]["dependencies"].append({"name": "wisp-tools"})
        self.assertEqual(len(boundaries.check_dependencies(metadata)), 1)

    def test_source_imports_and_public_reexports_are_guarded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            examples = {
                "crates/wisp-ui/src/backend/renderer.rs": "use cpui_render::Renderer;\n",
                "crates/wisp-ui/src/components/editor.rs": "use wisp_editor::Editor;\n",
                "crates/wisp/src/model.rs": "use wisp_ui::ShellView;\n",
                "crates/wisp/examples/render.rs": "use cpui_render::Renderer;\n",
                "crates/wisp/src/syntax.rs": "use winc_syntax::Token;\n",
                "crates/wisp/src/format.rs": "use winc_core::Change;\n",
                "crates/wisp-syntax/src/adapter.rs": "use winc_syntax::Token;\n",
                "crates/wisp-format/src/adapter.rs": "use winc_core::Change;\n",
            }
            for name, source in examples.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source, encoding="utf-8")
            self.assertEqual(len(boundaries.check_sources(root)), 5)
            (root / "crates/wisp-ui/src/backend/renderer.rs").write_text(
                "pub use cpui_render::Renderer;\n", encoding="utf-8"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 6)
            (root / "crates/wisp-ui/src/backend/renderer.rs").write_text(
                "pub(crate) use cpui_render::Color;\n", encoding="utf-8"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 6)
            (root / "crates/wisp-syntax/src/adapter.rs").write_text(
                "pub use winc_syntax::Token;\n", encoding="utf-8"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 7)
            (root / "crates/wisp-format/src/adapter.rs").write_text(
                "pub use winc_core::Change;\n", encoding="utf-8"
            )
            self.assertEqual(len(boundaries.check_sources(root)), 8)

    def test_host_syntax_allows_content_and_detector_methods_but_ignores_vendor(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            host = root / "crates/wisp-syntax/src/detector.rs"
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
                host = root / "crates/wisp-syntax/src/detector.rs"
                host.parent.mkdir(parents=True, exist_ok=True)
                host.write_text(source, encoding="utf-8")

                errors = boundaries.check_sources(root)
                self.assertEqual(len(errors), 1, errors)
                self.assertIn(
                    f"crates/wisp-syntax/src/detector.rs:{expected_line}:",
                    errors[0],
                )
                self.assertIn("must not reference winc_syntax::detect", errors[0])

    def test_check_sources_reads_utf8_files_with_non_ascii_text(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "crates/wisp-ui/src/components/settings.rs"
            source.parent.mkdir(parents=True, exist_ok=True)
            # Includes UTF-8 byte 0x90 (e.g. 中文字符) that fails under Windows cp1252.
            source.write_text(
                '// 设置页：全选当前块 / 再按全选整篇笔记\npub const TITLE: &str = "外观与字体设置";\n',
                encoding="utf-8",
            )
            self.assertEqual(boundaries.check_sources(root), [])


if __name__ == "__main__":
    unittest.main()
