"""What is made of flint.wit: the tables, the types for editors, and builds that go wrong."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from harness import API, ROOT, build
from flint_plugin_build import generate
from flint_plugin_build.__main__ import new_plugin


class Made(unittest.TestCase):
    def test_every_default_belongs_to_a_field(self):
        self.assertEqual(generate.stray_defaults(API, build.defaults()), [])

    def test_the_types_can_be_read(self):
        stubs = generate.Stubs(API, build.defaults())
        for name in ("types", "server", "on"):
            compile(getattr(stubs, name)(), f"{name}.pyi", "exec")
        self.assertIn("def send_message(player: HasId, message: str) -> None:", stubs.server())
        self.assertIn("def __init__(self, x: int, y: int, z: int, dimension: DimensionLike = 'overworld') -> None: ...", stubs.types())


class Builds(unittest.TestCase):
    def built(self, source: str, name="plugin.py") -> str:
        """What the tool says of a plugin that cannot be built."""
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "helper.py").write_text("def broken():\n    return 1 // 0\n")
            Path(folder, name).write_text(source, "utf-8")
            with self.assertRaises(build.Problem) as caught:
                build.build(folder)
            return str(caught.exception)

    def test_what_is_wrong_is_told_with_its_place(self):
        self.assertRegex(self.built("from flint_plugin import *\n\ndef x(:\n    pass\n"), r'(?s)File "plugin.py", line 3.*SyntaxError')
        self.assertEqual(
            self.built("import helper\n\nhelper.broken()\n"),
            "ZeroDivisionError: division by zero\n  at helper.py:2, in broken: return 1 // 0\n  at plugin.py:3, in <module>: helper.broken()",
        )
        said = self.built("from flint_plugin import *\nserver.broadcast('hi')\n")
        self.assertTrue(said.startswith("RuntimeError: server.broadcast was called while the plugin was being built.") and said.endswith("at plugin.py:2, in <module>: server.broadcast('hi')"), said)
        self.assertRegex(self.built("", "other.py"), "has no plugin.py")

    def test_a_new_plugin_can_be_built(self):
        with tempfile.TemporaryDirectory() as folder:
            new_plugin(f"{folder}/my-plugin")
            made = build.build(f"{folder}/my-plugin")
            self.assertEqual((made.id, made.version, made.wasm[:4]), ("my-plugin", API.version, b"\0asm"))
            with open(f"{folder}/my-plugin/pyproject.toml", "a", encoding="utf-8") as project:
                project.write("\n[tool.flint]\nimpact = 11\n")
            with self.assertRaisesRegex(build.Problem, "impact is 11, not a whole number from 1 to 10"):
                build.build(f"{folder}/my-plugin")
            self.assertEqual(build.impact_of({"tool": {"flint": {"impact": 10}}}), b"\0\x0f\x0cflint:impact10")
            with self.assertRaisesRegex(build.Problem, "is not empty"):
                new_plugin(f"{folder}/my-plugin")
            with self.assertRaisesRegex(build.Problem, "cannot be a plugin's name"):
                new_plugin(f"{folder}/My Plugin")

    def test_the_examples_go_by_the_types(self):
        try:
            import mypy  # noqa: F401
        except ImportError:
            self.skipTest("mypy is not here")
        build.write_types()
        for example in [*sorted((ROOT / "examples").iterdir()), ROOT / "tests/ground-python"]:
            run = subprocess.run(
                [sys.executable, "-m", "mypy", "--check-untyped-defs", "--follow-imports=silent", "--no-incremental", "plugin.py"],
                cwd=example, env={**os.environ, "MYPYPATH": str(ROOT)}, capture_output=True, text=True,
            )  # fmt: skip
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


if __name__ == "__main__":
    unittest.main()
