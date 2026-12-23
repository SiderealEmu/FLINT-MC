"""Packs the plugin API with the tool, and writes the types for editors: see pyproject.toml."""

import shutil
import sys
from pathlib import Path

from setuptools import setup
from setuptools.command.build_py import build_py

HERE = Path(__file__).resolve().parent


class Build(build_py):
    def run(self):
        super().run()
        if self.editable_mode:
            return
        sys.path.insert(0, str(HERE))
        from flint_plugin_build.build import source, write_types

        packed = Path(self.build_lib)
        for name in ("flint.wit", "defaults.json"):
            shutil.copyfile(source(name), packed / "flint_plugin_build" / name)
        write_types(packed / "flint_plugin")


setup(cmdclass={"build_py": Build})
