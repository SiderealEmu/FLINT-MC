"""Everything a plugin can ask the server for. (What editors read is `server.pyi`, which
`flint-plugin` makes.)"""

import _flint_tables as _tables
import flint_server as _raw
from componentize_py_types import Err as _Err

from . import _convert, types as _types
from ._meant import hint as _hint

__all__ = list(_tables.functions)


class ServerError(Exception):
    """The server cannot do that; the text says why."""


# Whether this runs in a server, or is still being built.
_state = {"running": False}


def _too_early(name):
    raise RuntimeError(f"server.{name} was called while the plugin was being built. Nothing runs before `on.enable`: call it there or in an event")


# What is one value and not several: `give_item(player, ItemStack("diamond", 5))`.
_as_one = {"BlockPos": "(0, 64, 0)", "Location": "(0, 64, 0)", "Vec3": "(0, 64, 0)", "ItemStack": 'ItemStack("diamond", 5)', "Effect": 'Effect("speed", duration="10s")'}


def _too_many(name, params, values):
    names = ", ".join(param for param, *_ in params)
    one = next((_as_one[type] for (_, type, *_), value in zip(params, values) if isinstance(type, str) and type in _as_one and isinstance(value, (int, float, str))), None)
    raise TypeError(f"{name} takes {len(params)} value{'' if len(params) == 1 else 's'} ({names}), not {len(values)}" + (f": {one} is one value" if one else ""))


def _make(name, params, fallible):
    known = {"too_many": _too_many, "call": getattr(_raw, name), "state": _state, "too_early": _too_early, "Again": _convert.Again, "Err": _Err, "ServerError": ServerError, "convert_all": _convert.convert_all, "params": params}
    said, given = [], []
    for i, (param, type, *left) in enumerate(params):
        said.append(f"{param}={left[0]!r}" if left else param)
        known[f"to_{i}"] = _convert.holder if param == "holder" else _convert.converter(type)
        given.append(f"to_{i}({param}, None)")
    lines = [
        f"def {name}({', '.join([*said, '*more'])}):",
        f"    if more: too_many({name!r}, params, [{''.join(f'{param}, ' for param, *_ in params)}*more])",
        "    try:",
        f"        given = ({''.join(f'{one}, ' for one in given)})",
        "    except Again:",
        "        given = None",
        "    if given is None:",
        f"        given = convert_all({name!r}, params, ({''.join(f'{param}, ' for param, *_ in params)}))",
        "    if not state['running']:",
        f"        too_early({name!r})",
    ]
    if fallible:
        lines += ["    try:", "        return call(*given)", "    except Err as error:", "        raise ServerError(error.value) from None"]
    else:
        lines += ["    return call(*given)"]
    exec("\n".join(lines), known)
    made = known[name]
    made.__module__ = __name__
    return made


def __getattr__(name):
    # (What the file names is what the server's owner is told that the plugin may do.)
    if name in _tables.unnamed:
        raise AttributeError(f"server.{name} was found nowhere in the plugin's code when it was built, so its file does not ask for it. Write the name out: server.{name}(...)")
    said = None if name.startswith("__") else _hint(name, __all__, _tables.instead)
    raise AttributeError(f"the server has no `{name}`{f': {said}' if said else ''}")


for _name, (_params, _fallible) in _tables.functions.items():
    globals()[_name] = _make(_name, _params, _fallible)


def _info(said):
    def log(level="info", message=None, *more):
        # (`server.log("Ready")`)
        return said("info", level) if message is None else said(level, message, *more)

    return log


def _each(wear):
    def set_equipment(id, slot, *more, **named):
        # (`server.set_equipment(mob, {"head": "iron_helmet", "hand": "bow"})`: all of it at once.)
        if not isinstance(slot, dict):
            return wear(id, slot, *more, **named)
        for one, item in slot.items():
            wear(id, one, item, *more, **named)

    return set_equipment


if "log" in globals():
    log = _info(globals()["log"])
if "set_equipment" in globals():
    set_equipment = _each(globals()["set_equipment"])

# Players and entities are asked themselves: `player.send_message("hi")` is `server.send_message(player, "hi")`.
for _of, _calls in _tables.theirs.items():
    for _brief, _name in _calls.items():
        for _one in (_name, _brief):
            if not hasattr(getattr(_types, _of), _one):
                setattr(getattr(_types, _of), _one, globals()[_name])
