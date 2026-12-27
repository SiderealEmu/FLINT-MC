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
from ._meant import hint

_SOMEBODY = ("player", "entity", "mob")
_WEB = ": `await fetch(url)` asks web pages"
_ready = collections.deque()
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
        if isinstance(error, AttributeError):
            # (What the SDK says is enough, and Python knows nothing of what only the server has.)
            if error.obj is server or "did you mean" in str(error):
                said = f"AttributeError: {error}"
            elif meant := _of_somebody(error.name, error.obj):
                said = f"AttributeError: {error}: {meant}"
        elif found := re.search(r"(\w+)\.__init__\(\) got an unexpected keyword argument '(\w+)'", said):
            said += f": did you mean {meant}?" if (meant := called_here(*found.groups())) else ""
        elif isinstance(error, NameError) and error.name and (meant := _instead_of(error)):
            said = f"NameError: there is no {error.name}: {meant}"
        lines.append(short(re.sub(r"^flint_plugin\.\w+\.", "", said)))
        for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-30)):
            if not frame.filename.startswith((_SDK, "<", "/python/")):
                line = frame.line if len(frame.line or "") <= 120 else f"{frame.line[:120]}..."
                lines.append(f"  at {short(frame.filename)}:{frame.lineno}, in {frame.name}" + (f": {line}" if line else ""))
        error = error.__cause__ or (None if error.__suppress_context__ else error.__context__)
        if error is not None:
            lines.append("because of:")
    return "\n".join(lines[:-1] if lines[-1] == "because of:" else lines)


def _call(name) -> str:
    first = next((param for param, *_ in _tables.functions[name][0]), None)
    return f"server.{name}({first}, ...)" if first in _SOMEBODY else f"server.{name}"


def _of_somebody(name, somebody) -> str | None:
    """What the server does with a player or a mob, for somebody who asked them for it: `player.send_message`."""
    if name in server.__all__:
        return f"did you mean {_call(name)}?"
    if not hasattr(somebody, "id"):
        return None
    if said := hint(name, (), _tables.instead, _call):
        return said
    theirs = [one for one, (params, _) in _tables.functions.items() if params and params[0][0] in _SOMEBODY]
    alike = [one for one in theirs if set(name.split("_")) <= set(one.split("_"))]
    meant = [_call(one) for one in (alike or difflib.get_close_matches(name, theirs, 3, 0.75))[:3]]
    return f"did you mean {' or '.join(meant)}?" if meant else None


def _instead_of(error: NameError) -> str | None:
    """What somebody meant who wrote a name that there is not: `broadcast(...)`, `world.set_block(...)`."""
    from . import __all__ as given

    if error.name in given:
        return f"write `from flint_plugin import {error.name}` at the top"
    if called := [error.name] if error.name in server.__all__ else difflib.get_close_matches(error.name, server.__all__, 2, 0.88):
        return f"did you mean {', '.join(f'server.{name}' for name in called)}?"
    line = next((frame.line or "" for frame in reversed(traceback.extract_tb(error.__traceback__, limit=-1))), "")
    asked = re.findall(rf"\b{re.escape(error.name)}\.(\w+)", line)
    close = [f"server.{name}" for name in asked if name in server.__all__] or difflib.get_close_matches(error.name, given, 3, 0.75)
    if close:
        return f"did you mean {', '.join(close)}?"
    return next(filter(None, (hint(name, (), _tables.instead) for name in (*asked, error.name))), None)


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
        if not _ready:
            return
        asyncio._set_running_loop(self)
        try:
            while _ready:
                handle = _ready.popleft()
                if not handle._cancelled:
                    handle._run()
        finally:
            asyncio._set_running_loop(None)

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
    except Exception as error:
        failed(what, error)


def call(what: str, run, *args):
    """Runs a part of the plugin, and whatever need not wait any longer after it."""
    result = None
    try:
        result = run(*args)
        if asyncio.iscoroutine(result):
            loop.create_task(_watched(what, result), name=what)
            result = None
    except Exception as error:
        failed(what, error)
    loop.run_ready()
    return result


# Questions whose answers come in a later event: who waits for them.
_waiting = {}


def wait_for(kind: str, number: int, player=None) -> asyncio.Future:
    future = loop.create_future()
    _waiting[kind, number] = (future, player)
    return future


def arrived(kind: str, number: int, answer=None, error: Exception | None = None) -> bool:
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
