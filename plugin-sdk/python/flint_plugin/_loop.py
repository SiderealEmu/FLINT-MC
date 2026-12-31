"""Lets `async` and `await` work, with Python's own asyncio: what waits goes on in a later tick of
the server, and the game goes on meanwhile."""

import asyncio
import collections
import difflib
import linecache
import math
import os
import re
import time
import traceback

import _flint_tables as _tables

from . import server
from ._convert import called_here
from ._meant import hint, nameless, of_inventory
from ._spots import OTHERWISE

_SOMEBODY = ("player", "entity", "mob")
_WEB = ": `await fetch(url)` asks web pages"
# What Python says of what a plugin cannot do, and what there is for it.
_NOT_HERE = {
    "can't start new thread": "a plugin has one thread: `async` functions wait side by side, and a `@job` works on another core",
    "[Errno -4] Non-recoverable": "a plugin opens no connections by itself: `await fetch(url)` asks web pages, and there are `websocket` and `tcp`",
    "wasi does not support processes": "a plugin cannot start other programs",
}
_ready = collections.deque()
# What is run whenever whoever ran is done.
looks = []
_tasks = {}  # what runs in a tick to come, by the number the server knows it by
_early = []  # what was to start before there was a server
_SDK = os.path.dirname(__file__)


def trace(error: BaseException) -> str:
    """An error as the log shows it: what it says, and where it was in the plugin's own files, the
    innermost place first."""
    lines, seen = [], set()
    while error is not None and id(error) not in seen:
        seen.add(id(error))
        if isinstance(error, ImportError):
            # (Python would look for the reason in a module that a plugin has not.)
            said = f"{type(error).__name__}: {error}{_WEB if error.name in ('requests', 'httpx', 'aiohttp', 'urllib3') else ''}"
        else:
            said = "".join(traceback.format_exception_only(error)).rstrip()
            said += next((f": {why}" for what, why in _NOT_HERE.items() if what in said), "")
        try:
            said = _meant(error, said)
        except Exception:
            pass  # (What looks for what was meant can be wrong as well, and must not hide what happened.)
        lines.append(short(re.sub(r"^flint_plugin\.\w+\.", "", said)))
        for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-30)):
            if not frame.filename.startswith((_SDK, "<", "/python/")):
                line = frame.line if len(frame.line or "") <= 120 else f"{frame.line[:120]}..."
                lines.append(f"  at {short(frame.filename)}:{frame.lineno}, in {frame.name}" + (f": {line}" if line else ""))
        error = error.__cause__ or (None if error.__suppress_context__ else error.__context__)
        if error is not None:
            lines.append("because of:")
    return "\n".join(lines[:-1] if lines[-1] == "because of:" else lines)


def _meant(error: BaseException, said: str) -> str:
    """What an error says, with what was meant if that can be known."""
    if isinstance(error, AttributeError):
        # (What the SDK says is enough, and Python knows nothing of what only the server has.)
        if error.obj is server or "did you mean" in str(error):
            said = f"AttributeError: {error}"
        elif error.name and (meant := _of_inventory(error) or _of_somebody(error.name, error.obj)):
            said = f"AttributeError: {error}: {meant}"
    elif found := re.search(r"(\w+)\.__init__\(\) got an unexpected keyword argument '(\w+)'", said):
        said += f": did you mean {meant}?" if (meant := called_here(*found.groups())) else ""
    elif (found := re.search(r"\b(\w+)\(\) (?:got an unexpected keyword argument '(\w+)'|missing \d+ required)", said)) and _tables.functions.get(found[1], (None,))[0]:
        meant = found[2] and called_here(*found.groups())
        said += f": {f'did you mean {meant}? It' if meant else 'it'} takes {', '.join(param for param, *_ in _tables.functions[found[1]][0])}"
    elif (found := re.search(r"\b(\w+)\(\) got multiple values for argument", said)) and any(type in ("BlockPos", "Location", "Vec3") for _, type, *_ in _tables.functions.get(found[1], ((),))[0]):
        said += ": a place is one value, such as (0, 64, 0)"
    elif "in 'await' expression" in said or "can't be awaited" in said:
        said += ": the server answers at once, without `await`. What takes its time is `await ask(player, form)`, `await sleep(20)`, `await fetch(url)`"
    elif isinstance(error, TypeError) and re.search(r"'(function|method)'", said) and (meant := _uncalled(error)):
        said += f": {meant}"
    elif isinstance(error, NameError) and error.name and (meant := _instead_of(error)):
        said = f"NameError: there is no {error.name}: {meant}"
    return said


def _uncalled(error) -> str | None:
    """What lacks its brackets where a value was wanted: `for player in server.online_players`."""
    line = next((frame.line for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-30)) if not frame.filename.startswith((_SDK, "<", "/python/"))), None)
    theirs = {brief for calls in _tables.theirs.values() for both in calls.items() for brief in both}
    for of, name in re.findall(r"(?<![\w.])((?:\w+\.)*\w+)\.(\w+)\b(?!\s*\()", line or ""):
        if name in _tables.functions if of == "server" else name in theirs:
            return f"{of}.{name} is a function, and what it gives is {of}.{name}()"
    return None


def _of_inventory(error: AttributeError) -> str | None:
    """`player.inventory().add("bread")`, `inv.clear()`: what somebody has is no thing of its own, but asked of them."""
    line = next((frame.line or "" for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-30)) if not frame.filename.startswith((_SDK, "<", "/python/"))), "")
    if "'NoneType' object" in str(error):
        # (`[item.id for item in player.inventory()]`)
        return "an empty slot is None in that list" if re.search(r"\b(inventory|ender_chest|container|equipment)\(", line) else None
    if not re.search(rf"\b(inv|equipment|\w*inventory)\s*(\(\s*\))?\s*\.\s*{error.name}\b", line):
        return None
    # (Whether or not the plugin's code names it: `_tables.theirs` has only what it does.)
    call = lambda one: f"player.{one}({'' if one in ('clear_inventory', 'held_slot', 'inventory') else '...'})"
    return of_inventory(error.name, [*_tables.theirs["Player"].values(), "clear_inventory"], _tables.instead, call)


def _call(name, of=None) -> str:
    # (Nothing more than its name is kept of a call that the plugin's code names nowhere.)
    params = _tables.functions[name][0] if name in _tables.functions else None
    if brief := next((brief for brief, call in _tables.theirs.get(of, {}).items() if call == name), None):
        return f"{of.lower()}.{brief}({'...' if params is None or len(params) > 1 else ''})"
    first = next((param for param, *_ in params or ()), None)
    return f"server.{name}({first}, ...)" if first in _SOMEBODY else f"server.{name}"


def _of_somebody(name, somebody) -> str | None:
    """What the server does with a player or a mob, for somebody who asked them for it: `player.send_message`."""
    of = type(somebody).__name__
    if of == "function" and somebody.__name__ == "content" and somebody.__module__ == "flint_plugin._about":
        return f"`content({name}={{...}})` adds them"
    if of in ("BlockPos", "Location", "Vec3"):
        meant = OTHERWISE.get(name.lower().replace("_", ""))
        return meant and hasattr(somebody, re.match(r"\w+", meant)[0]) and f"did you mean {meant}?" or None
    if of == "Entity" and name in _tables.theirs["Player"]:
        return "only players have it, and server.get_player(id) is the player, if it is one"
    word, own = name.lower().replace("_", ""), _tables.reads.get(of, {})
    if word in own:
        return f"did you mean {own[word]}?".replace("()", "(item)")
    if of == "EntityId" and (meant := _tables.reads["Entity"].get(word) or _tables.reads["Player"].get(word)):
        return f"did you mean {meant}?"
    if type(somebody) is int and (word in _tables.reads["Entity"] or name in ("uuid", "kind", "location", "health", "name")):
        return "that number is the id of a player or another entity, and server.get_entity(id) says who that is"
    if type(somebody) is int and (call := next((theirs[name] for theirs in _tables.theirs.values() if name in theirs), None)):
        return f"that number is the id of a player or another entity: did you mean {_call(call)}?"
    if name in ("set_data", "get_data", "data_keys"):
        # (`player.set_data("coins", 5)`: only mobs and blocks can keep something.)
        name = "set_metadata"
    if name == "raycast":
        name = "target_block"  # (It begins at their eyes.)
    if name in server.__all__:
        return f"did you mean {_call(name)}?"
    if not hasattr(somebody, "id"):
        return None
    if said := hint(name, (), _tables.instead, lambda one: _call(one, of)):
        return said
    theirs = [one for one, (params, _) in _tables.functions.items() if params and params[0][0] in _SOMEBODY]
    alike = [one for one in theirs if set(name.split("_")) <= set(one.split("_"))]
    meant = [_call(one, of) for one in (alike or difflib.get_close_matches(name, theirs, 3, 0.75))[:3]]
    return f"did you mean {' or '.join(meant)}?" if meant else None


def _instead_of(error: NameError) -> str | None:
    """What somebody meant who wrote a name that there is not: `broadcast(...)`, `world.set_block(...)`."""
    from . import __all__ as given

    line = next((frame.line or "" for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-1))), "")
    return nameless(error.name, line, given, server.__all__, _tables.instead)


def short(text: str) -> str:
    """Files by their names in the plugin's folder. (While it is built, folders are `/0`, `/1`...)"""
    return re.sub(r"(^|[\s\"'(])/\d+/", r"\1", text)


def keep_lines(files):
    """Keeps the lines of the plugin's files, which are not there any more when it runs."""
    for file in files:
        lines = linecache.getlines(file)
        linecache.cache[file] = (sum(map(len, lines)), None, lines, file)


def failed(what: str, error: BaseException):
    server.log("error", f"{what} failed: {trace(error)}")


class _TimerHandle(asyncio.TimerHandle):
    __slots__ = ("task",)


class _Loop(asyncio.AbstractEventLoop):
    """asyncio's loop, turned by the server's ticks and events."""

    def run_ready(self):
        """Runs everything that need not wait any longer."""
        # (Who looks once nothing is due any more may find something.)
        for look in (*looks, None):
            if _ready:
                with running():
                    while _ready:
                        handle = _ready.popleft()
                        if not handle._cancelled:
                            handle._run()
            if look:
                look()

    def call_soon(self, callback, *args, context=None):
        handle = asyncio.Handle(callback, args, self, context)
        _ready.append(handle)
        return handle

    call_soon_threadsafe = call_soon

    def call_later(self, delay, callback, *args, context=None):
        return self.call_at(self.time() + delay, callback, *args, context=context)

    def call_at(self, when, callback, *args, context=None):
        handle = _TimerHandle(when, callback, args, self, context)
        handle._scheduled = True
        ticks = max(1, math.ceil((when - self.time()) * 20 - 0.01))
        handle.task = later(ticks, 0, lambda: handle._cancelled or _ready.append(handle))
        return handle

    def _timer_handle_cancelled(self, handle):
        handle.task.cancel()

    def time(self):
        return time.monotonic()

    def create_future(self):
        return asyncio.Future(loop=self)

    def create_task(self, coro, *, name=None, context=None, **more):
        return asyncio.Task(coro, loop=self, name=name, context=context, **more)

    def call_exception_handler(self, context):
        error = context.get("exception")
        what = context.get("task") or context.get("future") or context.get("message")
        if error:
            failed(what.get_name() if isinstance(what, asyncio.Task) else "something that waited", error)
        else:
            server.log("warn", context.get("message", ""))

    def default_exception_handler(self, context):
        self.call_exception_handler(context)

    def get_exception_handler(self):
        return None

    def get_debug(self):
        return False

    def is_running(self):
        return True

    def is_closed(self):
        return False


loop = _Loop()


class running:
    """`with running():` what `asyncio` is asked in there finds the loop, as in `asyncio.create_task(...)`."""

    __slots__ = ("before",)

    def __enter__(self):
        self.before = asyncio._get_running_loop()
        asyncio._set_running_loop(loop)

    def __exit__(self, *_):
        asyncio._set_running_loop(self.before)


class Later:
    """Something that runs later, or again and again. `cancel()` ends it."""

    def __init__(self, first: int, again: int, run):
        self._when = (first, again)
        self._run = run
        self._task = None
        self.cancelled = False

    def _start(self):
        if not self.cancelled:
            self._task = server.schedule(*self._when)
            _tasks[self._task] = self

    def cancel(self):
        self.cancelled = True
        if _tasks.pop(self._task, None):
            server.cancel_task(self._task)


def later(first: int, again: int, run) -> Later:
    task = Later(max(0, math.ceil(first)), max(0, math.ceil(again)), run)
    if server._state["running"]:
        task._start()
    else:
        _early.append(task)
    return task


def due(number: int):
    """What a task that is due does; None if it is not one of these."""
    task = _tasks.get(number)
    if task and not task._when[1]:
        del _tasks[number]
    return task and task._run


def start_early():
    for task in _early:
        task._start()
    _early.clear()


async def _watched(what: str, coroutine):
    try:
        return await coroutine
    except asyncio.CancelledError:
        pass
    except (Exception, SystemExit) as error:
        failed(what, error)


def _run_at_once(main, **_):
    main.close()
    raise RuntimeError("a plugin's `async` functions run by themselves, so there is no `asyncio.run`: `asyncio.create_task(...)` starts one, and those after `@on...`, `@command` and `@every` can be `async`")


_slept, _sleep = [], time.sleep


def _no_sleep(seconds):
    if not server._state["running"]:
        return _sleep(seconds)
    if seconds > 0 and not _slept:
        _slept.append(seconds)
        at = next((f" (at {short(frame.filename)}:{frame.lineno})" for frame in reversed(traceback.extract_stack(limit=30)) if not frame.filename.startswith((_SDK, "<", "/python/"))), "")
        server.log("warn", f"`time.sleep` does not wait here, or the whole game would wait with it: `await sleep(\"1s\")` in an `async` function does{at}")


asyncio.run, time.sleep = _run_at_once, _no_sleep


def call(what: str, run, *args, late=None):
    """Runs a part of the plugin, and whatever need not wait any longer after it. An `async` function that did not
    have to wait for anything has its answer by then; whoever else has one is heard by `late`."""
    result = task = None
    try:
        with running():
            result = run(*args)
        if asyncio.iscoroutine(result):
            task, result = loop.create_task(_watched(what, result), name=what), None
    except (Exception, SystemExit) as error:
        failed(what, error)
    loop.run_ready()
    if task and task.done():
        return None if task.cancelled() else task.result()
    if task and late:
        task.add_done_callback(lambda task: None if task.cancelled() else late(task.result()))
    return result


# Questions whose answers come in a later event: who waits for them.
_waiting = {}


def wait_for(kind: str, number, player=None) -> asyncio.Future:
    if kind == "land" and (kind, number) in _waiting:
        return _waiting[kind, number][0]  # (Two can wait for the same land.)
    future = loop.create_future()
    _waiting[kind, number] = (future, player)
    return future


def land_of(chunks) -> tuple:
    """What chunks go by here."""
    return tuple((str(chunk.dimension), chunk.x, chunk.z) for chunk in chunks)


def arrived(kind: str, number, answer=None, error: Exception | None = None) -> bool:
    """Hands an answer on. False: nobody here waits for that one."""
    future, _ = _waiting.pop((kind, number), (None, None))
    if future is None:
        return False
    if not future.done():
        future.set_exception(error) if error else future.set_result(answer)
    return True


def gone(player: int):
    """Whoever left answers no more."""
    for key in [key for key, (_, asked) in _waiting.items() if asked == player]:
        arrived(*key)
