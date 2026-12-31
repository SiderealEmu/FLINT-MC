"""The plugin as Flint sees it: what the world `plugin` in `flint.wit` asks for, around what the
plugin's own module says. This is where a built plugin begins."""

import ast
import gc
import importlib.util
import logging
import os
import random
import sys

import _flint_project
import _flint_tables
import flint_events
import flint_types as raw
import wit
from componentize_py_types import Err

from . import _about, _commands, _convert, _jobs, _keep, _land, _lines, _loop, _menus, _people, _settings, _standing, _words, on, server  # noqa: F401
from ._loop import call, failed, loop, trace
from .types import ChunkOutcome, CommandSender, EntityId, JobEnd, Outcome

# ----- what Python writes and logs goes to the server's log -----


class _Writes:
    """`print` and errors that Python tells by itself."""

    encoding, errors = "utf-8", "replace"

    def __init__(self, level):
        self.level = level
        self.line = ""

    def write(self, text):
        self.line += text
        *lines, self.line = self.line.split("\n")
        for line in lines:
            say(self.level, line)
        return len(text)

    def flush(self):
        pass

    def isatty(self):
        return False


class _Logs(logging.Handler):
    def emit(self, record):
        level = next((name for least, name in ((40, "error"), (30, "warn"), (20, "info"), (10, "debug")) if record.levelno >= least), "trace")
        text = record.getMessage()
        if record.exc_info and record.exc_info[1]:
            text += f"\n{trace(record.exc_info[1])}"
        say(level, text if record.name == "root" else f"{record.name}: {text}")


_building = []


def say(level: str, line: str):
    if server._state["running"]:
        server.log(level, line)
    else:
        _building.append((level, line))


sys.stdout, sys.stderr = _Writes("info"), _Writes("error")
logging.basicConfig(level=logging.INFO, handlers=[_Logs()], force=True)

# ----- the plugin itself: its file runs once, when the plugin is built -----


def _all_of_it():
    """The files of the plugin's own, and all that is imported somewhere in the middle of them: no
    file is there any more when the plugin runs."""
    seen = {}
    while new := [m for m in list(sys.modules.values()) if (getattr(m, "__file__", None) or "").startswith(os.path.join(_about.folder(), "")) and m.__file__ not in seen]:
        for module in new:
            with open(module.__file__, encoding="utf-8") as file:
                tree = ast.parse(file.read())
            seen[module.__file__] = module
            for node in ast.walk(tree):
                names = []
                if isinstance(node, ast.Import):
                    names = [(alias.name, None) for alias in node.names]
                elif isinstance(node, ast.ImportFrom):
                    whole = "." * node.level + (node.module or "")
                    names = [(whole, None), *((f"{whole}{'' if whole.endswith('.') else '.'}{alias.name}", whole) for alias in node.names)]
                for name, _ in names:
                    try:
                        importlib.import_module(name, module.__package__ or None)
                    except Exception:
                        pass
    _loop.keep_lines(seen)


def _start():
    # (A plugin that is a package has its files one folder further in.)
    whole = importlib.util.find_spec(_flint_project.module.partition(".")[0])
    _about._folder[0] = os.path.dirname(list(whole.submodule_search_locations)[0] if whole.submodule_search_locations else whole.origin)
    importlib.import_module(_flint_project.module)
    for name in ("_strptime", "datetime", "encodings.idna", "encodings.latin_1", "unicodedata", "uuid"):
        importlib.import_module(name)
    _all_of_it()
    _standing.listen()
    return _about.info_of(_flint_project.info), _about.all_content()


try:
    _info, _content = _start()
except Exception as _error:
    # (For `flint-plugin build`, which shows what is between the two marks.)
    raise RuntimeError(f"\x02{trace(_error)}\x03") from None
_words.belong_to(_info.id)
_convert.things |= {one.name: f"{_info.id}:{one.name}" for one in (*_content.items, *_content.blocks, *_content.mobs)}
_convert.skins |= {one.name for one in _content.skins}

# ----- answers -----

_ALLOW = {name: _convert.convert(answer, "pass" if name == "ask" else "heard" if answer == "Heard" else "allow", name) for name, (_, _, answer) in _flint_tables.events.items() if name not in ("complete", "word", "run_job", "make_chunk")}
_UNHANDLED = {name: _convert.convert(_flint_tables.events[name][2], "unhandled", name) for name in _ALLOW}


_NUMBERS = ("f32", "f64", "u8", "u16", "u32", "u64", "s32", "s64")


# What only tells of something.
_told = {event for event, (_, _, answer) in _flint_tables.events.items() if answer == "Heard"}
_not_stopped = set()


def _cannot_stop(event: str):
    """`return False` for on.quit: said once."""
    if event in _not_stopped:
        return
    _not_stopped.add(event)
    before = {"join": ": `on.login` can keep somebody out", "death": ": `on.dying` can save them", "entity_death": ": `on.dying` can save them"}.get(event, "")
    server.log("warn", f"on.{event} only tells, and what it returns stops nothing{before}")


def _in_its_case(event: str, value):
    """`return amount / 2` for `on.damage` and `return message.strip()` for `on.chat`: the first case that takes such a value."""
    kind, cases = _flint_tables.types.get(_flint_tables.events[event][2], (None, ()))
    if kind != "variant" or isinstance(value, str) and value.lower() in ("allow", "cancel", "deny", *(case for case, *_ in cases)):
        return value
    first = lambda fits: next((case for case, _, type in cases if type is not None and fits(type)), None)
    if isinstance(value, (int, float)):
        case = first(lambda type: type in _NUMBERS)
    else:
        # (One line of a sign or one item is a list as well.)
        text = isinstance(value, str)
        case = text and first(lambda type: type == "string") or (text or isinstance(value, list)) and first(lambda type: type[0] == "list")
    return {case: value} if case else value


def _answer(event: str, value):
    """What a function returned, as the answer the event wants. Nothing: let it happen."""
    if value is None or value is True:
        return _ALLOW[event]
    if event in _told:
        # (Nobody asked: it has happened already, or happens in any case.)
        if value is False or value == "cancel":
            _cannot_stop(event)
        elif event in ("join", "quit", "death") and isinstance(value, str) and value.lower() not in ("allow", "heard", "unhandled"):
            failed(f"on.{event}", TypeError(f"what is returned for on.{event} is a text, and nobody reads it: `on.announce` can return ChatOutcome.Rewrite(...) for what all read of it"))
        return _ALLOW[event]
    try:
        return _convert.convert(_flint_tables.events[event][2], "cancel" if value is False else _in_its_case(event, value), f"what is returned for on.{event}")
    except Exception as error:
        failed(f"on.{event}", error)
        return _ALLOW[event]


def _never_that(of: str, block: str) -> str | None:
    """What to say of `block == "stone"` or `block == "minecraft:grass_block"`: a block is its whole id, with its state."""
    try:
        whole = server.turned_block(block, "none", "none")
    except server.ServerError:
        return f"there is no block {block!r}"
    if whole == block:
        return None
    if "[" in whole:
        return f"{of} is never {block!r}, but with its state, such as {whole!r}: {of}.startswith({whole.partition('[')[0] + '['!r}) asks for all of them"
    return f"{of} is never {block!r}, but the whole id, {whole!r}"


_too_late = set()


def _answered_late(event: str, value):
    """What an `async` function had to say after all, and nobody could wait for."""
    if event in _too_late or event in _told or value is None or value is True:
        return
    try:
        _convert.convert(_flint_tables.events[event][2], "cancel" if value is False else _in_its_case(event, value), event)
    except Exception:
        return  # (It never was an answer.)
    _too_late.add(event)
    server.log("warn", f"what on.{event} returned came too late: it had waited for something (`await`), and the event cannot wait. Decide before the first `await`")


# Which of what an event tells are the ids of entities.
_ids = {event: ids for event, (_, params, _) in _flint_tables.events.items() if (ids := [i for i, name in enumerate(params) if name in ("attacker", "by", "entity", "killer", "shooter", "source", "thrower")])}


def _ask_all(event: str, *args):
    """Calls the functions for an event, until one has something to say to it but "let it happen"."""
    # (Who is told only the id of somebody asks the same: `killer.give_item("bread")`.)
    if ids := _ids.get(event):
        args = [EntityId(one) if i in ids and type(one) is int else one for i, one in enumerate(args)]
    for run in on._handlers.get(event, ()):
        result = call(f"on.{event}", run, *args, late=lambda value: _answered_late(event, value))
        if result is not None and result is not True:
            # (`return f"[VIP] {player}: {message}"`: that is the whole line, and not what they wrote.)
            whole = event == "chat" and isinstance(result, str) and args[0].name in result and args[0].name not in args[1]
            return {"format": result} if whole else result
    return None


def _command(sender, name: str, args: list):
    command = _commands.of(name, args)
    if not command:
        return None
    asked = _commands.CommandCall(sender, name, args)
    if command.refused(asked):
        return Outcome.ALLOW
    try:
        done = call(f"/{name}", command.start, asked)
    finally:
        asked._now = False
    return Outcome.CANCEL if done is False else Outcome.ALLOW


def _candidates(sender, name: str, args: list):
    command = _commands.of(name, args[:-1])
    if not command:
        return None
    typed = args[-1].lower() if args else ""
    found = call(f"the completion of /{name}", command.candidates, _commands.CommandCall(sender, name, args))
    return [word for word in map(str, found or ()) if word.lower().startswith(typed)]


def _tcp(line, event):
    told = _lines.tcp_news(line, event)
    if type(told) is tuple:
        call("what listens on a port", *told)
    return bool(told)


def _timer(task):
    due = _loop.due(task)
    if due:
        due()
    return due is not None


def _job_over(job, _, end):
    return _jobs.job_over(job, end)


# What the SDK does with an event itself. False or None: it is the plugin's.
_first = {
    "command": _command,
    "timer": _timer,
    "chunks_ready": lambda chunks: _loop.arrived("land", _loop.land_of(chunks), chunks),
    "form_response": lambda player, form, response: _loop.arrived("form", form, response),
    "menu_click": lambda player, menu, slot, click: _menus.clicked(player, menu, slot, click),
    "menu_close": lambda player, menu, items: _menus.closed(player, menu, items),
    "place_found": lambda request, found: _loop.arrived("place", request, found),
    "http_response": _lines.http_news,
    "socket": _lines.socket_news,
    "tcp": _tcp,
    "job_done": _job_over,
    "job_progress": lambda job, _, part: _jobs.job_told(job, part),
    # (Whoever is back has another id: what is said of them is enough, see _people.py.)
    "join": lambda player: None,
    "quit": lambda player: _loop.gone(player.id),
}


def _event(name: str):
    first, theirs = _first.get(name), on._handlers.get(name)
    # An event nobody here wants is one Flint need not send again.
    if not first and not theirs:
        return lambda self, *args: _UNHANDLED[name]
    if not first:
        return lambda self, *args: _answer(name, _ask_all(name, *args))

    def both(self, *args):
        try:
            mine = first(*args)
            loop.run_ready()
        except Exception as error:
            failed(f"on.{name}", error)
            mine = None
        if mine:
            return mine if type(mine) is type(_ALLOW[name]) else _ALLOW[name]
        # (Not "unhandled": the next one may well be for the SDK.)
        return _answer(name, _ask_all(name, *args)) if theirs else _ALLOW[name]

    return both


class _Events:
    def on_complete(self, sender, command, args):
        try:
            found = _candidates(sender, command, args)
            if found is None and (found := _ask_all("complete", sender, command, args)) is None:
                return None
            return _convert.convert(("list", "string"), found, "what is returned for on.complete")
        except Exception as error:
            failed("on.complete", error)
            return None

    def on_word(self, word, detail, about):
        said = _words.say(word, detail, about)
        said = _ask_all("word", word, detail, about) if said is None else said
        return None if said is None else str(said)

    def run_job(self, name, given):
        """A job. This is a copy of the plugin that is asked nothing else: it was not enabled."""
        _begin()
        if name not in _jobs.jobs:
            return _convert.convert("JobEnd", _ask_all("run_job", name, given) or JobEnd.UNHANDLED, "what is returned for on.run_job")
        try:
            return raw.JobEnd_Done(_jobs.do(name, given))
        except Exception as error:
            return raw.JobEnd_Failed(trace(error))

    def make_chunk(self, wanted):
        """A chunk of land. This copy of the plugin does nothing else, and is asked for one after another."""
        _begin()
        make = _land.lands.get(wanted.land)
        if not make:
            if _land.lands:
                return raw.ChunkOutcome_Failed(f"there is no land `{wanted.land}`, only {', '.join(_land.lands)}")
            return _convert.convert("ChunkOutcome", _ask_all("make_chunk", wanted) or ChunkOutcome.UNHANDLED, "what is returned for on.make_chunk")
        try:
            chunk = _land.LandChunk(wanted)
            if hasattr(make(chunk), "__await__"):
                raise TypeError("land is made at once: a function for it cannot be `async`")
            return raw.ChunkOutcome_Made(_convert.convert("MadeChunk", chunk.made(), "the chunk"))
        except Exception as error:
            return raw.ChunkOutcome_Failed(trace(error))


for _name, (_long, _, _) in _flint_tables.events.items():
    if not hasattr(_Events, _long):
        setattr(_Events, _long, _event(_name))
    setattr(_Events, _long, _people.turn(getattr(_Events, _long)))
flint_events.guest(_Events)


def _begin():
    """From here on the plugin runs in a server (and is no longer being built)."""
    if not server._state["running"]:
        server._state["running"] = True
        random.seed()


@wit.guest
class _Plugin:
    def info(self):
        return _info

    def content(self):
        return _content

    @_people.turn
    def enable(self):
        _begin()
        try:
            _keep.storage._begin()
            _keep._begin()
            for level, line in _building:
                server.log(level, line)
            for place, of, block in _flint_project.blocks:
                if why := _never_that(of, block):
                    server.log("warn", f"{place}: {why}")
            for command in _commands.commands.values():
                if command.words and command.spec.permission:
                    server.register_permission({"node": command.spec.permission, "description": f"/{command.name}", "default_level": command.spec.op_level})
            for spec in _commands.specs():
                server.register_command(spec)
            _words.register()
            _loop.start_early()
            for run in on._handlers.get("enable", ()):
                with _loop.running():
                    result = run()
                if hasattr(result, "__await__"):
                    # One that waits for something goes on later: from then on its errors are logged.
                    task = loop.create_task(result, name="on.enable")
                    loop.run_ready()
                    if task.done():
                        task.result()
                loop.run_ready()
            _standing.start()
        except (Exception, SystemExit) as error:
            raise Err(trace(error)) from None

    @_people.turn
    def disable(self):
        for run in on._handlers.get("disable", ()):
            call("on.disable", run)
        call("keeping what is in the storage", _keep.look_at_all)


# (What is there now stays: it need not be looked through again and again for what can go.)
gc.collect()
gc.freeze()
