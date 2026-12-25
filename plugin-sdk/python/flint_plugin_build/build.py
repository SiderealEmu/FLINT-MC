"""Makes a plugin's `.wasm` file out of its Python files, with componentize-py: Python itself is in it."""

from __future__ import annotations

import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

from .generate import Stubs, read_defaults, tables
from .wit import Api, read_wit

HERE = Path(__file__).resolve().parent
SDK = HERE.parent / "flint_plugin"


class Problem(Exception):
    """Something the plugin's author can mend."""


def source(name: str) -> Path:
    """`flint.wit` or `defaults.json`: as they were packed with this tool, from the copy `flint --new-plugin` makes, or from the repository."""
    for path in (HERE / name, *(folder / name for up in (HERE.parent, HERE.parent.parent) for folder in (up / "wit", up))):
        if path.exists():
            return path
    raise Problem(f"{name} is missing: is this a whole copy of flint-plugin?")


def api() -> Api:
    return read_wit(source("flint.wit").read_text("utf-8"))


def defaults() -> dict:
    return read_defaults(source("defaults.json").read_text("utf-8"))


def write_types(folder: Path = SDK) -> None:
    """Writes the `.pyi` files that editors and type checkers read, where they are not there yet."""
    stubs = Stubs(api(), defaults())
    for name in ("types", "server", "on"):
        path, text = folder / f"{name}.pyi", getattr(stubs, name)()
        if not path.exists() or path.read_text("utf-8") != text:
            path.write_text(text, "utf-8")


def project_of(folder: Path) -> dict:
    path = folder / "pyproject.toml"
    if not path.exists():
        return {}
    try:
        return tomllib.loads(path.read_text("utf-8"))
    except ValueError as error:
        raise Problem(f"{path}: {error}") from None


def entry_of(folder: Path, project: dict) -> str:
    """The module a plugin starts with: what its pyproject.toml says, or a file with a usual name."""
    named = project.get("tool", {}).get("flint", {}).get("main")
    for name in [named] if named else ["plugin", "main"]:
        name = name.removesuffix(".py")
        path = folder.joinpath(*name.split("."))
        if path.with_suffix(".py").exists() or (path / "__init__.py").exists():
            return name
    raise Problem(f"{folder} has no {named or 'plugin.py'}")


def info_of(project: dict, folder: Path, entry: str) -> dict:
    """What the plugin is called and so on, for what the plugin itself does not say."""
    said = project.get("project", {})
    authors = [one["name"] for one in said.get("authors", []) if "name" in one]
    return {
        "id": said.get("name", folder.name if entry in ("plugin", "main") else entry).lower().replace(".", "-"),
        "version": said.get("version", "0.1.0"),
        "description": said.get("description", ""),
        "authors": authors,
    }


def impact_of(project: dict) -> bytes:
    """`[tool.flint] impact = 4`, how heavy the plugin is, as the part of its file that says it."""
    impact = project.get("tool", {}).get("flint", {}).get("impact")
    if impact is None:
        return b""
    if type(impact) is not int or not 1 <= impact <= 10:
        raise Problem(f"pyproject.toml: impact is {impact!r}, not a whole number from 1 to 10")
    name, text = b"flint:impact", str(impact).encode()
    # (All of it is shorter than 128 bytes, so each length is one byte.)
    return bytes([0, 1 + len(name) + len(text), len(name)]) + name + text


@dataclass
class Built:
    wasm: bytes
    id: str
    folder: Path
    version: str


def lay_out(made: Path, read: Api, entry: str, info: dict) -> None:
    """Puts together what goes into a plugin besides its own files."""
    shutil.copytree(SDK, made / "flint_plugin", ignore=shutil.ignore_patterns("*.pyi", "__pycache__"))
    (made / "_flint_tables.py").write_text(tables(read, defaults()), "utf-8")
    (made / "_flint_project.py").write_text(f"module = {entry!r}\ninfo = {info!r}\n", "utf-8")
    # What componentize-py makes of the server's side, under names without a version in them.
    for name, whole in {"types": "imports.flint_types", "server": "imports.flint_server", "events": "exports.flint_events"}.items():
        (made / f"flint_{name}.py").write_text(f"import sys\n\nimport wit.{whole}\n\nsys.modules[__name__] = wit.{whole}\n", "utf-8")


def componentize(read: Api, *args: str | Path) -> subprocess.CompletedProcess:
    names = [
        *(f"--import-interface-name=flint:plugin/{name}@{read.version}=flint_{name}" for name in ("types", "server")),
        f"--export-interface-name=flint:plugin/events@{read.version}=flint_events",
    ]
    tool = [sys.executable, "-c", "import componentize_py; componentize_py.script()", "-q", "-d", source("flint.wit"), "-w", "plugin"]
    return subprocess.run([*tool, *names, *args], capture_output=True, encoding="utf-8", errors="replace")


def build(where: str | Path) -> Built:
    """Builds the plugin in a folder, or the one file it is."""
    where = Path(where).resolve()
    if not where.exists():
        raise Problem(f"there is no {where}")
    folder = where if where.is_dir() else where.parent
    project = project_of(folder) if where.is_dir() else {}
    entry = entry_of(folder, project) if where.is_dir() else where.stem
    info, impact = info_of(project, folder, entry), impact_of(project)
    read = api()
    with tempfile.TemporaryDirectory(prefix="flint-plugin-") as made:
        lay_out(Path(made), read, entry, info)
        out = Path(made, "plugin.wasm")
        run = componentize(read, "componentize", "flint_plugin._run", "-p", made, "-p", folder, "-o", out)
        if run.returncode or not out.exists():
            raise Problem(told(run.stderr + run.stdout))
        return Built(out.read_bytes() + impact, info["id"], folder, read.version)


def told(output: str) -> str:
    """What went wrong, out of all that componentize-py has to say about it."""
    if ours := re.search("\x02(.*?)\x03", output, re.S):
        # (All lines but the first come further in than they were.)
        return ours[1].replace("\n    ", "\n")
    if "No module named 'componentize_py'" in output:
        return "componentize-py is missing: `pip install componentize-py==0.26.0`"
    return output.strip()
