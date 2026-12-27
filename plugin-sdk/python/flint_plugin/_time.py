"""Doing things later, and waiting for answers. A tick is a twentieth of a second."""

from . import server
from ._loop import Later, call, later, loop, wait_for
from .types import FormResponse


def _run(run, args, name):
    if not callable(run):
        raise TypeError(f"{name}: what to do is missing. A function belongs there: {name}(20, tick)")
    return lambda: call(getattr(run, "__name__", "a task"), run, *args)


def after(ticks: int, run, *args) -> Later:
    """Runs something once, this many ticks from now. `.cancel()` calls it off."""
    return later(ticks, 0, _run(run, args, "after"))


def every(ticks: int, run=None, *args):
    """Runs something again and again, every so many ticks: `@every(20)` before a function, or
    `clock = every(20, tick)`, which `clock.cancel()` ends."""
    ticks = max(1, ticks)
    if run is not None:
        return later(ticks, ticks, _run(run, args, "every"))

    def decorated(run):
        later(ticks, ticks, _run(run, (), "every"))
        return run

    return decorated


async def sleep(ticks: int) -> None:
    """`await sleep(20)` goes on a second later. The game goes on meanwhile, so look players up again."""
    future = loop.create_future()
    task = later(ticks, 0, lambda: future.done() or future.set_result(None))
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
