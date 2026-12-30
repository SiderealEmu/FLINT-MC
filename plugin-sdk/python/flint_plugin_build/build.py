"""Makes a plugin's `.wasm` file out of its Python files, with componentize-py: Python itself is in it."""

from __future__ import annotations

import ast
import builtins
import os
import re
import runpy
import shutil
import subprocess
import symtable
import sys
import tempfile
import tomllib
from collections.abc import Callable, MutableMapping
from dataclasses import dataclass
from pathlib import Path

from .generate import Stubs, asked_of_them, briefly, instead_of, is_there, read_defaults, read_otherwise, tables
from .reads import as_values, brought_in, handed_on, reads_in
from .wit import Api, pascal, read_wit, snake, wit_of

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
    # (There is no choice.)
    if not named and len(only := [path.stem for path in folder.glob("*.py") if path.stem.isidentifier()]) == 1:
        return only[0]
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
    odd: list[str]  # what looks wrong in it


# Calls that the SDK has in it for all plugins (one only in what it says), and what one uses of it that needs them.
LOOKS = ["looking_at", "target_block", "target_entity"]
STANDS = ["npc(", "hologram("]
CLICKS = ["click", "clickEvent", "click_event", "hover", "hoverEvent", "hover_event", "MessagePart"]
BEHIND: dict[str, list[str]] = {"broadcast_parts": CLICKS, "send_parts": CLICKS, "create_world": [], "eye_location": LOOKS, "block": ["on_use", "on_interact"], "spawn_npc": ["npc("], "set_equipment": ["npc("], "spawn_entity": ["hologram("], "merge_entity_data": ["hologram("], "set_saved": STANDS, "is_in_play": STANDS, "http_send": ["fetch"], "inventory": ["equipment"], "player_by_uuid": ["get_player"], "raycast": LOOKS, "set_inventory": ["clear_inventory"], "set_slot": ["set_equipment"], "show_form": ["ask"], "socket_open": ["websocket", "WebSocket"], "tcp_connect": ["tcp"], "tcp_listen": ["tcp"], "turned_block": []}


def named_in(folder: Path) -> Callable[[str], bool]:
    """Whether the plugin in this folder calls something of the server, by the call's name in Python: its
    file asks for no more than that. Whoever puts names together (`getattr(server, name)`) asks for everything."""
    # (What the SDK itself calls. A call that it only speaks of, in a text, is none.)
    called = (node.func for file in SDK.glob("*.py") for node in ast.walk(ast.parse(file.read_text("utf-8"))) if isinstance(node, ast.Call))
    own = {name.attr for name in called if isinstance(name, ast.Attribute) and isinstance(name.value, ast.Name) and name.value.id == "server"}
    own |= {"get_entity", "get_player"}  # (An `EntityId` asks them.)
    words: set[str] = set()
    asked: set[str] = set()
    for at, folders, files in os.walk(folder):
        # (Nothing can be imported from the others: the copy of the SDK, what is hidden, libraries of this computer.)
        folders[:] = [name for name in folders if name.isidentifier() and not Path(at, name, "pyvenv.cfg").exists()]
        for file in files:
            if file.endswith(".py"):
                text = Path(at, file).read_text("utf-8", "replace")
                if re.search(r"\b(getattr|vars|dir)\(\s*server\b|\bserver\.__", text):
                    return lambda name: True
                words.update(re.findall(r"\w+", text))
                words.update(re.findall(r"(?<!\.)\b(?:npc|hologram)\(", text))
                asked.update(re.findall(r"\.\s*(\w+)\s*\(", text))  # (`mob.remove()` is `server.remove_entity(mob)`.)
                if re.search(r"\binteract\([^)]*\bblock\s*=", text):
                    words.add("block")  # (Which block that is, is asked of the server: flint_plugin/on.py.)
    before = {snake(call.name): [snake(was) for was in call.was] for call in api().functions if call.was}
    is_named = lambda name: name in words or briefly(name) != name and briefly(name) in asked
    return lambda name: any(map(is_named, [name, *before.get(name, ())])) or (any(word in words for word in BEHIND[name]) if name in BEHIND else name in own)


def own_files(folder: Path) -> list[Path]:
    """The plugin's own files with code in them."""
    found = []
    for at, folders, files in os.walk(folder):
        folders[:] = [name for name in folders if name.isidentifier() and name != "tests" and not Path(at, name, "pyvenv.cfg").exists()]
        found += (Path(at, file) for file in files if file.endswith(".py"))
    return sorted(found)


def names_given() -> list[str]:
    """What `from flint_plugin import *` brings."""
    code = (SDK / "__init__.py").read_text("utf-8")
    return [*ast.literal_eval(re.search(r"^__all__ = (\[.*?^\])", code, re.M | re.S)[1]), "Ok", "Err", *map(pascal, api().types)]


def nameless_in(text: str, given: list[str]) -> list[tuple[int, str]]:
    """The names that a file asks for and nobody ever gave to anything, with the lines where they stand first.
    Python itself says so only once it gets there."""
    if re.search(r"\bNameError\b|\bglobals\(\)|\bexec\(", text):
        return []  # (It knows what it does.)
    there, asked, tree = {*dir(builtins), "__file__", "__path__"}, set(), ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom) and any(name.name == "*" for name in node.names):
            if node.module != "flint_plugin":
                return []  # (Who knows what that brings.)
            there.update(given)
    scopes = [symtable.symtable(text, "", "exec")]
    for scope in scopes:
        scopes += scope.get_children()
        for symbol in scope.get_symbols():
            # (Python takes a function `top` for the whole file: `is_global` says yes to all that is in it.)
            if scope is not scopes[0] and not symbol.is_declared_global() and (symbol.is_local() or symbol.is_free()):
                continue
            if symbol.is_assigned() or symbol.is_imported() or symbol.is_namespace():
                there.add(symbol.get_name())
            elif symbol.is_referenced():
                asked.add(symbol.get_name())
    found = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.Name) and node.id in asked - there:
            found[node.id] = min(found.get(node.id, node.lineno), node.lineno)
    return [(line, name) for name, line in found.items()]


#: How much of what is odd in a plugin's files is told where it cannot be built.
MOST_ODD = 15


def unknown_in(folder: Path, known: list[str], blocks: list[tuple[str, str, str]] | None = None, id: str = "plugin") -> list[str]:
    """What the plugin's files name that there is not, what they call of `server` that is no call of it, and what they
    read that is nowhere, each with its place. What they look for first (`hasattr(server, "new_call")`) is left out.
    Into `blocks` go those that something is compared with: the place, what is compared, and the block."""
    odd, calls, meant = [], instead_of(defaults()), runpy.run_path(str(SDK / "_meant.py"))
    given, read, others = names_given(), api(), read_otherwise(defaults())
    theirs = {of: {brief: snake(call.name) for brief, call in asked.items()} for of, asked in asked_of_them(read, defaults()).items()}

    there = {snake(call.name) for call in read.functions if is_there(call)}
    before = {snake(was) for call in read.functions for was in call.was}
    getters = {snake(call.name) for call in read.functions if call.result and not call.params}
    spots, places = runpy.run_path(str(SDK / "_spots.py")), {of: type(of, (), {}) for of in ("Location", "BlockPos")}
    spots["give"](*places.values(), None)

    def asked(sort, name, what):
        if sort in places:
            meant_by = spots["OTHERWISE"].get(what.lower().replace("_", ""))
            # (`block.type`: it is only where one is.)
            if sort == "BlockPos" and what in ("type", "block", "block_type", "name", "id", "kind", "material", "state", "data"):
                return f"server.block({name}) says what stands there"
            return "" if hasattr(places[sort], what) else meant_by and f"did you mean {name}.{meant_by}?"
        if sort == "Never":
            return set(meant["NEVER"])
        if sort == "Said":
            return meant["only_said"](what, name)
        if sort == "Inventory":
            return meant["of_inventory"](what, [*theirs["Player"], "clear_inventory"], calls, lambda one: f"{name}.{one}({'' if one == 'clear_inventory' else '...'})")
        if (own := theirs.get(sort)) is None:
            return None
        if what in own or what in own.values() or what in there or (sort == "Player" and what in ("ask", "open_menu", "clear_inventory", *LOOKS)):
            return ""
        briefs = {call: brief for brief, call in own.items()} | {brief: brief for brief in own}
        return meant["hint"](what, own, calls, lambda one: f"{name}.{briefs[one]}(...)" if one in briefs else f"server.{one}")

    classes = {one.name: {way.name for way in one.body if isinstance(way, ast.FunctionDef)} for one in ast.parse((SDK / "_keep.py").read_text("utf-8")).body if isinstance(one, ast.ClassDef)}
    kept = {"db": classes["Database"], "storage": classes["Storage"] | {*dir(MutableMapping)}}
    brought = set()
    events = [snake(event.name.removeprefix("on-")) for event in read.events]
    texts = [file.read_text("utf-8", "replace") for file in own_files(folder)]
    for file, text in zip(own_files(folder), texts):
        try:
            tree = ast.parse(text)
        except (SyntaxError, ValueError):
            continue  # (Told when it is run.)
        nodes = list(ast.walk(tree))
        brought |= brought_in(tree)
        compared = lambda line, name, block, file=file: blocks is None or blocks.append((f"{file.relative_to(folder)}:{line}", name, block))
        odd += dict.fromkeys((file, line, said) for line, said in reads_in(tree, read, others, asked, compared))
        lines = text.splitlines()
        for line, name in nameless_in(text, given):
            said = meant["nameless"](name, lines[line - 1], given, known, calls)
            odd.append((file, line, f"there is no {name}" + (f": {said}" if said else "")))
        # (`def on_join(player): ...`, and nothing above it.)
        for run in tree.body:
            if isinstance(run, (ast.FunctionDef, ast.AsyncFunctionDef)) and not run.decorator_list and run.name.startswith("on_") and run.name[3:] in events:
                if sum(len(re.findall(rf"\b{run.name}\b", one)) for one in texts) == 1:
                    odd.append((file, run.lineno, f"nobody calls {run.name}: `@on.{run.name[3:]}` above it makes it hear of that event"))
        # (`import flint_plugin as flint`, and then `flint.run(...)`)
        whole = {name.asname or name.name for node in nodes if isinstance(node, ast.Import) for name in node.names if name.name == "flint_plugin"}
        for node in nodes:
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id in whole and node.attr not in {*given, "types"} and not (SDK / f"{node.attr}.py").exists() and not node.attr.startswith("_"):
                said = meant["nameless"](node.attr, "", (), known, calls)
                odd.append((file, node.lineno, f"flint_plugin has no {node.attr}" + (f": {said}" if said else "")))
        ours = {name.asname or name.name for node in nodes if isinstance(node, ast.ImportFrom) and node.module == "flint_plugin" for name in node.names}
        # (`from flint_plugin import plugin`)
        for node in nodes:
            for name in node.names if isinstance(node, ast.ImportFrom) and node.module == "flint_plugin" and not node.level else ():
                if name.name not in {*given, "*", "types"} and not (SDK / f"{name.name}.py").exists():
                    said = meant["nameless"](name.name, "", given, known, calls)
                    odd.append((file, getattr(name, "lineno", node.lineno), f"flint_plugin has no {name.name}" + (f": {said}" if said else "")))
        # (`db.execute(...)`, as other libraries have it.)
        stored = {node.id for node in nodes if isinstance(node, ast.Name) and isinstance(node.ctx, ast.Store)} | {node.arg for node in nodes if isinstance(node, ast.arg)}
        called = {node.func for node in nodes if isinstance(node, ast.Call)}
        for node in nodes:
            # (`@on("join")`)
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == "on" and ours & {"on", "*"} and "on" not in stored:
                name = node.args[0].value if node.args and isinstance(node.args[0], ast.Constant) else None
                name = re.sub("^(on|player)", "", str(name).lower().replace("_", ""))
                name = next((one for one in events if one.replace("_", "") == name), "join")
                odd.append((file, node.lineno, f"`on` is no function: `@on.{name}` above a function has it hear of that event"))
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and (of := node.value.id) in kept and ours & {of, "*"} and of not in stored and node.attr not in kept[of] and (of == "db" or node in called):
                odd.append((file, node.lineno, f"{of} has no `{node.attr}`: {meant['kept'][of]}"))
        theirs = any(isinstance(node, ast.Name) and node.id == "server" and isinstance(node.ctx, ast.Store) or isinstance(node, ast.arg) and node.arg == "server" for node in nodes)
        if theirs or not ours & {"server", "*"}:
            continue
        # (`for player in server.online_players`)
        values, handed = as_values(tree), handed_on(tree)
        for node in nodes:
            if not isinstance(node, ast.Attribute) or not isinstance(node.value, ast.Name) or node.value.id != "server":
                continue
            if (node in values and node.attr in known) or (node in handed and node.attr in getters):
                odd.append((file, node.lineno, f"server.{node.attr} is a function, and what it gives is server.{node.attr}()"))
        for node in nodes:
            call = node.func if isinstance(node, ast.Call) else None
            if not isinstance(call, ast.Attribute) or not isinstance(call.value, ast.Name) or call.value.id != "server":
                continue
            if call.attr not in known and call.attr not in before and not re.search(rf"[\"']{re.escape(call.attr)}[\"']", text):
                said = meant["belongs"](call.attr) or meant["hint"](call.attr, known, calls)
                odd.append((file, node.lineno, f"there is no server.{call.attr}" + (f": {said}" if said else "")))
    # (`item.id == "ruby"`)
    whose = lambda why: re.sub(r"'minecraft:(\w+)'$", lambda one: f"'{id}:{one[1]}'" if one[1] in brought else one[0], why)
    return [f"{file.relative_to(folder)}:{line}: {whose(why)}" for file, line, why in sorted(odd)]


def lay_out(made: Path, read: Api, entry: str, info: dict, named: Callable[[str], bool] = lambda name: True, blocks: list | None = None) -> None:
    """Puts together what goes into a plugin besides its own files. `named`: which calls its file names. `blocks`: see
    `unknown_in`."""
    whole = source("flint.wit").read_text("utf-8")
    (made / "flint.wit").write_text(wit_of(whole, lambda name: named(snake(name))), "utf-8")
    unnamed = [snake(f.name) for f in read.functions if not named(snake(f.name))]
    read.functions = [f for f in read.functions if named(snake(f.name))]
    shutil.copytree(SDK, made / "flint_plugin", ignore=shutil.ignore_patterns("*.pyi", "__pycache__"))
    (made / "_flint_tables.py").write_text(tables(read, defaults(), unnamed), "utf-8")
    (made / "_flint_project.py").write_text(f"module = {entry!r}\ninfo = {info!r}\nblocks = {blocks or []!r}\n", "utf-8")
    # What componentize-py makes of the server's side, under names without a version in them.
    for name, whole in {"types": "imports.flint_types", "server": "imports.flint_server", "events": "exports.flint_events"}.items():
        (made / f"flint_{name}.py").write_text(f"import sys\n\nimport wit.{whole}\n\nsys.modules[__name__] = wit.{whole}\n", "utf-8")


def componentize(read: Api, wit: Path, *args: str | Path) -> subprocess.CompletedProcess:
    names = [
        *(f"--import-interface-name=flint:plugin/{name}@{read.version}=flint_{name}" for name in ("types", "server")),
        f"--export-interface-name=flint:plugin/events@{read.version}=flint_events",
    ]
    tool = [sys.executable, "-c", "import componentize_py; componentize_py.script()", "-q", "-d", wit, "-w", "plugin"]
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
    blocks = []
    odd = unknown_in(folder, [snake(f.name) for f in read.functions] + re.findall(r"^(?:def|class) ([A-Za-z]\w*)", (SDK / "server.py").read_text("utf-8"), re.M), blocks, info["id"])
    names = named_in(folder)
    with tempfile.TemporaryDirectory(prefix="flint-plugin-") as made:
        lay_out(Path(made), read, entry, info, lambda name: names(name) or name == "turned_block" and bool(blocks), blocks)
        out = Path(made, "plugin.wasm")
        run = componentize(read, Path(made, "flint.wit"), "componentize", "flint_plugin._run", "-p", made, "-p", folder, "-o", out)
        if run.returncode or not out.exists():
            # (What stops it is seldom all that is wrong.)
            why = told(run.stderr + run.stdout)
            besides = "\n".join(line for line in odd[:MOST_ODD] if line.split(": ")[1] not in why)
            raise Problem(why + (f"\nWhat is odd in the plugin's files:\n{besides}" if besides else ""))
        return Built(out.read_bytes() + impact, info["id"], folder, read.version, odd)


def told(output: str) -> str:
    """What went wrong, out of all that componentize-py has to say about it."""
    if ours := re.search("\x02(.*?)\x03", output, re.S):
        # (All lines but the first come further in than they were.)
        return ours[1].replace("\n    ", "\n")
    if "No module named 'componentize_py'" in output:
        return "componentize-py is missing: `pip install componentize-py==0.26.0`"
    return output.strip()
