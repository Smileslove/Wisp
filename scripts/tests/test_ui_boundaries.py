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
            {"id": "ui", "name": "fleek-ui", "dependencies": [{"name": "fleek-core", "kind": "dev"}]},
            {"id": "app", "name": "fleek", "dependencies": [{"name": "winc-render", "rename": "renderer"}]},
            {"id": "core", "name": "fleek-core", "dependencies": [{"name": "fleek-ui"}]},
        ]
        self.assertEqual(len(boundaries.check_dependencies({"workspace_members": ["ui", "app", "core"], "packages": packages})), 3)

    def test_source_imports_and_public_reexports_are_guarded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            examples = {
                "crates/fleek-ui/src/backend/renderer.rs": "use winc_render::Renderer;\n",
                "crates/fleek-ui/src/components/editor.rs": "use fleek_editor::Editor;\n",
                "crates/fleek/src/model.rs": "use fleek_ui::ShellView;\n",
                "crates/fleek/examples/render.rs": "use winc_render::Renderer;\n",
            }
            for name, source in examples.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source)
            self.assertEqual(len(boundaries.check_sources(root)), 3)
            (root / "crates/fleek-ui/src/backend/renderer.rs").write_text("pub use winc_render::Renderer;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 4)
            (root / "crates/fleek-ui/src/backend/renderer.rs").write_text("pub(crate) use winc_render::Color;\n")
            self.assertEqual(len(boundaries.check_sources(root)), 4)


if __name__ == "__main__":
    unittest.main()
