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

    def test_source_imports_and_public_reexports_are_guarded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            examples = {
                "crates/jotray-ui/src/backend/renderer.rs": "use winc_render::Renderer;\n",
                "crates/jotray-ui/src/components/editor.rs": "use jotray_editor::Editor;\n",
                "crates/jotray/src/model.rs": "use jotray_ui::ShellView;\n",
                "crates/jotray/examples/render.rs": "use winc_render::Renderer;\n",
            }
            for name, source in examples.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source)
            self.assertEqual(len(boundaries.check_sources(root)), 3)
            (root / "crates/jotray-ui/src/backend/renderer.rs").write_text("pub use winc_render::Renderer;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 4)
            (root / "crates/jotray-ui/src/backend/renderer.rs").write_text("pub(crate) use winc_render::Color;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 4)


if __name__ == "__main__":
    unittest.main()
