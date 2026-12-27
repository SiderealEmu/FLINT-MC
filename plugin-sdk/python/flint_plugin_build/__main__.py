"""The command `flint-plugin`: see README.md."""

from __future__ import annotations

import os
import re
import sys
import time
from pathlib import Path

from .build import SDK, Problem, build, write_types

USAGE = """flint-plugin new <folder>                     starts a plugin
flint-plugin build [folder] [--out file.wasm]   builds it (--watch: again after every change)
flint-plugin types                              writes the types for editors"""

# What a new plugin begins as. (`flint --new-plugin` takes the same files.)
STARTER = Path(__file__).resolve().parent / "starter"


def near(path: Path) -> str:
    return os.path.relpath(path) if path.is_relative_to(Path.cwd()) else str(path)


def new_plugin(folder: str) -> None:
    path = Path(folder).resolve()
    if not re.fullmatch(r"[a-z][a-z0-9_-]*", path.name):
        raise Problem(f'"{path.name}" cannot be a plugin\'s name: a small letter first, then a to z, 0 to 9, _ and -')
    if path.exists() and any(path.iterdir()):
        raise Problem(f"{path} is not empty")
    (path / "tests").mkdir(parents=True, exist_ok=True)
    for name in ("pyproject.toml", "plugin.py", "hello.test"):
        text = (STARTER / name).read_text("utf-8").replace('"my-plugin"', f'"{path.name}"')
        (path / ("tests/hello.test" if name == "hello.test" else name)).write_text(text, "utf-8")
    (path / ".gitignore").write_text("__pycache__/\n.venv/\n*.wasm\n", "utf-8")
    print(f"{near(path)} is a plugin now. Next:\n  flint-plugin build {near(path)}")


def build_plugin(folder: str, out: str | None) -> None:
    started = time.monotonic()
    built = build(folder)
    for line in built.odd:
        print(line, file=sys.stderr, flush=True)
    path = Path(out).resolve() if out else built.folder / f"{built.id}.wasm"
    path.parent.mkdir(parents=True, exist_ok=True)
    # (Whole at once: a server that watches its plugins never sees half of it.)
    half = path.with_name(f".{path.name}.part")
    half.write_bytes(built.wasm)
    half.replace(path)
    print(f"{near(path)}: {len(built.wasm) / 1e6:.1f} MB, plugin API {built.version}, in {time.monotonic() - started:.1f} s", flush=True)


def seen(folder: Path) -> dict:
    """When each file a plugin is built from was last changed."""
    files = {}
    for root, folders, names in os.walk(folder):
        folders[:] = [name for name in folders if name[0] != "." and name not in ("__pycache__", "node_modules", "venv")]
        for name in names:
            if name[0] != "." and not name.endswith((".wasm", ".pyc")):
                try:
                    files[os.path.join(root, name)] = os.stat(os.path.join(root, name)).st_mtime_ns
                except OSError:
                    pass
    return files


def watch_plugin(folder: str, out: str | None) -> None:
    before = None
    where = Path(folder).resolve()
    while True:
        now = seen(where if where.is_dir() else where.parent)
        if now != before:
            before = now
            try:
                build_plugin(folder, out)
            except Problem as problem:
                print(problem, file=sys.stderr, flush=True)
        time.sleep(0.5)


def main(args: list[str] | None = None) -> int:
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(errors="replace")
    command, *args = (sys.argv[1:] if args is None else args) or ["help"]
    try:
        if command == "new" and len(args) == 1:
            new_plugin(args[0])
        elif command == "types" and not args:
            write_types()
            print(f"The types are in {near(SDK)}")
        elif command == "build":
            out = None
            if "--out" in args and args.index("--out") + 1 < len(args):
                at = args.index("--out")
                out = args[at + 1]
                del args[at : at + 2]
            again = "--watch" in args
            args = [arg for arg in args if arg != "--watch"]
            if len(args) > 1 or any(arg.startswith("-") for arg in args):
                print(USAGE, file=sys.stderr)
                return 2
            write_types()
            (watch_plugin if again else build_plugin)(args[0] if args else ".", out)
        else:
            print(USAGE)
            return 0 if command in ("help", "--help", "-h") else 2
    except Problem as problem:
        print(problem, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
