"""Doing things later, and waiting for answers. A tick is a twentieth of a second."""

from collections.abc import Callable, Mapping
from datetime import timedelta
from inspect import iscoroutine
from typing import TypeVar, overload

from . import _convert, on, server
from ._loop import Later, call, land_of, later, loop, wait_for
from .types import ButtonForm, ChunkPos, ConfirmForm, EntityId, FormResponse, Player, RayTarget

F = TypeVar("F", bound=Callable)
_units = {"ticks": 1, "seconds": 20, "minutes": 1200, "hours": 72000, "days": 1728000}


def ticks(time: str | int | timedelta, what: str) -> int:
    """So many ticks: a number of them, or `"30s"`, `"10m"`, `"1h 30m"`."""
    if isinstance(time, str):
        if (found := _convert.in_ticks(time)) is None:
            raise ValueError(f"{what} is {time!r}, not {_convert.A_TIME}")
        return found
    return round(time.total_seconds() * 20) if isinstance(time, timedelta) else time


def _wait(name: str, time, units: dict) -> int:
    """How long that is: `every("30s")`, or `every(seconds=30)`."""
    if odd := [unit for unit in units if unit not in _units]:
        raise TypeError(f"{name} takes no {odd[0]}=...: what can be named there is {', '.join(_units)}, as in {name}(seconds=30)")
    if (time is None) != bool(units):
        raise TypeError(f"{name}: the time is {'said twice' if units else f'missing: {_convert.A_TIME} belongs there'}")
    return ticks(time, f"{name}: the time") if time is not None else round(sum(_units[unit] * many for unit, many in units.items()))


def _run(run, args, name):
    if not callable(run):
        raise TypeError(f"{name}: what to do is missing. A function belongs there: {name}(20, tick)")
    return lambda: call(getattr(run, "__name__", "a task"), run, *args)


@overload
def after(time: int | str | timedelta, run: Callable, *args) -> Later: ...
@overload
def after(time: int | str | timedelta) -> Callable[[F], F]: ...
@overload
def after(*, ticks: float = 0, seconds: float = 0, minutes: float = 0, hours: float = 0, days: float = 0) -> Callable[[F], F]: ...
def after(time=None, run=None, *args, **units):
    """Runs something once, this many ticks (or `"30s"`, `"10m"`, `"1h 30m"`) from now: `@after(20)` before a function,
    or `fuse = after(20, bang)`, which `fuse.cancel()` calls off."""
    if callable(time):
        # (`after(bang, seconds=5)`)
        time, run, args = (run, time, args) if run is None or isinstance(run, (int, str, timedelta)) else (None, time, (run, *args))
    wait = _wait("after", time, units)
    if run is not None:
        return later(wait, 0, _run(run, args, "after"))

    def decorated(run):
        later(wait, 0, _run(run, (), "after"))
        return run

    return decorated


@overload
def every(time: int | str | timedelta, run: Callable, *args) -> Later: ...
@overload
def every(time: int | str | timedelta) -> Callable[[F], F]: ...
@overload
def every(*, ticks: float = 0, seconds: float = 0, minutes: float = 0, hours: float = 0, days: float = 0) -> Callable[[F], F]: ...
def every(time=None, run=None, *args, **units):
    """Runs something again and again, every so many ticks (or `"30s"`, `"10m"`, `"1h 30m"`): `@every(20)` before a
    function, or `clock = every(20, tick)`, which `clock.cancel()` ends."""
    if callable(time):
        time, run, args = (run, time, args) if run is None or isinstance(run, (int, str, timedelta)) else (None, time, (run, *args))
    each = max(1, _wait("every", time, units))
    if run is not None:
        return later(each, each, _run(run, args, "every"))

    def decorated(run):
        later(each, each, _run(run, (), "every"))
        return run

    return decorated


async def sleep(time: int | str | timedelta | None = None, **units: float) -> None:
    """`await sleep(20)` or `await sleep("1s")` goes on a second later. The game goes on meanwhile, so look players up again."""
    future = loop.create_future()
    task = later(_wait("sleep", time, units), 0, lambda: future.done() or future.set_result(None))
    try:
        await future
    finally:
        task.cancel()


async def ask(player, form=None, buttons=None, **form_of):
    """Asks a player something, and waits for the answer: `if await ask(player, "Sure?"): ...`,
    `await ask(player, "Where to?", ["Home", "Spawn"])`, `await ask(player, InputForm("What?", [...]))`.

    It is the number of the button for a `ButtonForm`, True or False for a `ConfirmForm`, and a list with
    what each field holds for an `InputForm`. None: they closed the form or left.
    """
    if buttons is not None:
        form_of["buttons"] = buttons
    if isinstance(form, str):
        # (No more than that is asked with yes or no.)
        form = {"title": form, **form_of} if form_of.keys() - {"body"} else ConfirmForm(form, **form_of)
    elif form is not None and form_of:
        form, form_of = None, {**(form if isinstance(form, Mapping) else vars(form)), **form_of}
    does = {}
    match await wait_for("form", server.show_form(player, _without_doing(form_of if form is None else form, does)), getattr(player, "id", player)):
        case FormResponse.Values(values):
            return [getattr(one, "value", None) for one in values]
        case FormResponse.Button(value) | FormResponse.Confirmed(value):
            if value in does and iscoroutine(answer := does[value](player, value)):
                await answer
            return value


def _without_doing(form, does: dict):
    """`buttons=[{"text": "Home", "on_click": go_home}]`: what a button does goes into `does`, and is no part of what they see."""
    has = form if isinstance(form, Mapping) else vars(form) if isinstance(form, ButtonForm) else {}
    buttons = has.get("buttons")
    if not isinstance(buttons, (list, tuple)) or not any(isinstance(one, Mapping) and one.get("on_click") is not None for one in buttons):
        return form
    for i, one in enumerate(buttons):
        if isinstance(one, Mapping) and one.get("on_click") is not None:
            does[i] = on._fitted(one["on_click"], ["player", "button"]) if callable(one["on_click"]) else None
            if does[i] is None:
                raise TypeError("ask: on_click of a button has to be a function that takes some of player, button")
    return {**has, "buttons": [{key: own for key, own in one.items() if key != "on_click"} if isinstance(one, Mapping) else one for one in buttons]}


def _look(player, range, stops):
    eyes = server.eye_location(player)
    return eyes and server.raycast(eyes, eyes.direction(), range, stops, player)


def _looking_at(player, range=5):
    return _look(player, range, ("blocks", "entities"))


def _target_block(player, range=5):
    hit = _look(player, range, "blocks")
    return hit and hit.target.value


def _target_entity(player, range=5):
    hit = _looking_at(player, range)
    return hit.target.value if hit and isinstance(hit.target, RayTarget.Entity) else None


def _clear_inventory(player):
    server.set_inventory(player, [])


Player.ask = EntityId.ask = ask
Player.clear_inventory = EntityId.clear_inventory = _clear_inventory
Player.looking_at = EntityId.looking_at = _looking_at
Player.target_block = EntityId.target_block = _target_block
Player.target_entity = EntityId.target_entity = _target_entity


async def find_place(near, kind, what: str):
    """Looks for the nearest biome or structure of a kind, and waits for it. None: there is none around."""
    return await wait_for("place", server.find_place(near, kind, what))


async def when_loaded(start, end=None):
    """Brings the land from one corner to the other where nobody is near, and waits until it is there: `await when_loaded(a, b)`.

    Before that, nothing can be built in it. It stays there and runs until the plugin stops, 1,024 chunks at most, or
    until `server.release_chunks(chunks)` with the chunks that this gives.
    """
    a = _convert.convert("BlockPos", start, "when_loaded: start")
    b = a if end is None else _convert.convert("BlockPos", end, "when_loaded: end")
    (x, to_x), (z, to_z) = (sorted(at // 16 for at in both) for both in ((a.x, b.x), (a.z, b.z)))
    # (One more than a plugin may hold is enough to be told so.)
    chunks = [ChunkPos(a.dimension, x + i, z + k) for i in range(min(to_x - x + 1, 1025)) for k in range(min(to_z - z + 1, 1025))][:1025]
    server.hold_chunks(chunks)
    return await wait_for("land", land_of(chunks))
