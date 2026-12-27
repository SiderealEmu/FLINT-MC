"""Doing things later, and waiting for answers. A tick is a twentieth of a second."""

import re

from . import server
from ._loop import Later, call, later, loop, wait_for
from .types import FormResponse


_LONG = {"t": 1, "s": 20, "m": 1200, "h": 72_000, "d": 1_728_000, "w": 12_096_000}
_PART = r"\d+(?:\.\d+)?\s*[tsmhdw]"


def ticks(time: str | int, what: str) -> int:
    """So many ticks: a number of them, or `"30s"`, `"10m"`, `"1h 30m"`."""
    if isinstance(time, str):
        if not re.fullmatch(rf"\s*(?:{_PART}\s*)+", time):
            raise ValueError(f"{what} is {time!r}, not a time such as '30s', '10m' or '1h 30m'")
        return round(sum(float(part[:-1]) * _LONG[part[-1]] for part in re.findall(_PART, time)))
    return time


def _run(run, args, name):
    if not callable(run):
        raise TypeError(f"{name}: what to do is missing. A function belongs there: {name}(20, tick)")
    return lambda: call(getattr(run, "__name__", "a task"), run, *args)


def after(time: int | str, run, *args) -> Later:
    """Runs something once, this many ticks (or `"30s"`, `"10m"`, `"1h 30m"`) from now. `.cancel()` calls it off."""
    return later(ticks(time, "after: the time"), 0, _run(run, args, "after"))


def every(time: int | str, run=None, *args):
    """Runs something again and again, every so many ticks (or `"30s"`, `"10m"`, `"1h 30m"`): `@every(20)` before a
    function, or `clock = every(20, tick)`, which `clock.cancel()` ends."""
    each = max(1, ticks(time, "every: the time"))
    if run is not None:
        return later(each, each, _run(run, args, "every"))

    def decorated(run):
        later(each, each, _run(run, (), "every"))
        return run

    return decorated


async def sleep(time: int | str) -> None:
    """`await sleep(20)` or `await sleep("1s")` goes on a second later. The game goes on meanwhile, so look players up again."""
    future = loop.create_future()
    task = later(ticks(time, "sleep: the time"), 0, lambda: future.done() or future.set_result(None))
    try:
        await future
    finally:
        task.cancel()


async def ask(player, form):
    """Asks a player something, and waits for the answer: `if await ask(player, ConfirmForm("Sure?")): ...`

    It is the number of the button for a `ButtonForm`, True or False for a `ConfirmForm`, and a list with
    what each field holds for an `InputForm`. None: they closed the form or left.
    """
    match await wait_for("form", server.show_form(player, form), getattr(player, "id", player)):
        case FormResponse.Values(values):
            return [getattr(one, "value", None) for one in values]
        case FormResponse.Button(value) | FormResponse.Confirmed(value):
            return value


async def find_place(near, kind, what: str):
    """Looks for the nearest biome or structure of a kind, and waits for it. None: there is none around."""
    return await wait_for("place", server.find_place(near, kind, what))
