"""Runs a plugin in the Python that runs the tests, with a server that only writes down what it is asked."""

import contextlib
import importlib
import os
import sys
import tempfile
import textwrap
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from flint_plugin_build import build  # noqa: E402
from flint_plugin_build.wit import snake  # noqa: E402

API = build.api()
_made = tempfile.TemporaryDirectory(prefix="flint-plugin-tests-")
MADE = Path(_made.name)
build.lay_out(MADE, API, "plugin", {"id": "test", "version": "1.0.0", "description": "", "authors": []})
_bindings = build.componentize(API, MADE / "flint.wit", "bindings", MADE)
assert _bindings.returncode == 0, _bindings.stderr


class Run:
    """A plugin as Flint sees it. `asked` holds every call to the server, as `(name, ...values)`."""

    def __init__(self, source: str, **answers):
        self.asked = []
        self.tasks = 0
        self.answers = {"schedule": self._schedule, **answers}
        for name in [name for name in sys.modules if name.partition(".")[0] in ("flint_plugin", "wit", "plugin", "helper", "flint_types", "flint_server", "flint_events", "_flint_project", "_flint_tables", "componentize_py_exports")]:
            del sys.modules[name]
        self.folder = tempfile.TemporaryDirectory()
        Path(self.folder.name, "plugin.py").write_text(textwrap.dedent(source), "utf-8")
        path, out, err = sys.path[:], sys.stdout, sys.stderr
        sys.path[:0] = [str(MADE), self.folder.name]
        importlib.invalidate_caches()
        try:
            raw = importlib.import_module("wit.imports.flint_server")
            for function in API.functions:
                setattr(raw, snake(function.name), self._asked(snake(function.name)))
            run = importlib.import_module("flint_plugin._run")
        finally:
            sys.path[:], sys.stdout, sys.stderr = path, out, err
        self.types = sys.modules["flint_plugin.types"]
        self.events, self.plugin, self.stdout = run._Events(), run._Plugin(), run._Writes("info")
        sys.modules["flint_plugin._loop"].short = lambda text: text.replace(os.path.join(self.folder.name, ""), "")
        self.sdk = sys.modules["flint_plugin"]

    def _asked(self, name):
        def ask(*values):
            self.asked.append((name, *values))
            answer = self.answers.get(name)
            if isinstance(answer, Exception):
                raise answer
            return self._anew(answer(*values) if callable(answer) else answer)

        return ask

    def _anew(self, told):
        """Whom the server tells of is told of anew each time: all of it, in its order."""
        if isinstance(told, list):
            return [self._anew(one) for one in told]
        if type(told) not in (self.types.Player, self.types.Entity):
            return told
        said = {**vars(told), **vars(told).get("_last", {})}
        return type(told)(*[said[field] for field in told.__dataclass_fields__])

    def _schedule(self, first, again):
        self.tasks += 1
        return self.tasks

    def take(self):
        asked, self.asked[:] = self.asked[:], []
        return asked

    def enable(self):
        with contextlib.redirect_stdout(self.stdout):
            self.plugin.enable()
        return self.take()

    def disable(self):
        with contextlib.redirect_stdout(self.stdout):
            self.plugin.disable()
        return self.take()

    def command(self, words: str, player=None, **given):
        """Runs a command as somebody typed it, whose parts were given that; what the server was asked meanwhile."""
        self.answers["command_values"] = [self.types.CommandGiven(name, value) for name, value in given.items()]
        name, *args = words.split(" ")
        sender = self.types.CommandSender.Player(self._anew(player)) if player else self.types.CommandSender.CONSOLE
        self.answer = self.events.on_command(sender, name, args)
        return [asked for asked in self.take() if asked[0] != "command_values"]

    def player(self, name="Steve", id=1, **more):
        t = self.types
        values = {field: None for field in t.Player.__dataclass_fields__}
        values.update(id=id, name=name, uuid=f"{id:08}-0000", op_level=0, location=t.Location(0.5, 64.0, -3.5, 0.0, 0.0))
        # (As the server says it: all of it, in its order.)
        return t.Player(*{**values, **more}.values())
