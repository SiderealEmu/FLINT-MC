"""Everything a plugin can ask the server for. (What editors read is `server.pyi`, which
`flint-plugin` makes.)"""

import _flint_tables as _tables
import flint_server as _raw
from componentize_py_types import Err as _Err

from . import _convert, types as _types

__all__ = list(_tables.functions)


class ServerError(Exception):
    """The server cannot do that; the text says why."""


# Whether this runs in a server, or is still being built.
_state = {"running": False}


def _too_early(name):
    raise RuntimeError(f"server.{name} was called while the plugin was being built. Nothing runs before `on.enable`: call it there or in an event")


def _spare(type):
    """What stands for "nothing" at the end of a call."""
    return {"option": "None", "list": "()"}.get(type[0]) if isinstance(type, tuple) else "False" if type == "bool" else None


def _make(name, params, fallible):
    known = {"call": getattr(_raw, name), "state": _state, "too_early": _too_early, "Again": _convert.Again, "Err": _Err, "ServerError": ServerError, "convert": _convert.convert}
    said, given, again, optional = [], [], [], True
    for i, (param, type) in reversed(list(enumerate(params))):
        left = _spare(type) if optional else None
        optional = left is not None
        said.insert(0, f"{param}={left}" if optional else param)
        known[f"to_{i}"], known[f"type_{i}"] = _convert.converter(type), type
        given.insert(0, f"to_{i}({param}, None)")
        again.insert(0, f"convert(type_{i}, {param}, {f'{name}: {param}'!r})")
    lines = [
        f"def {name}({', '.join(said)}):",
        "    try:",
        f"        given = ({''.join(f'{one}, ' for one in given)})",
        "    except Again:",
        "        given = None",
        "    if given is None:",
        f"        given = ({''.join(f'{one}, ' for one in again)})",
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
    from difflib import get_close_matches

    # (What the file names is what the server's owner is told that the plugin may do.)
    if name in _tables.unnamed:
        raise AttributeError(f"server.{name} was found nowhere in the plugin's code when it was built, so its file does not ask for it. Write the name out: server.{name}(...)")
    close = get_close_matches(name, __all__, 3)
    raise AttributeError(f"the server has no `{name}`{f': did you mean {', '.join(close)}?' if close else ''}")


for _name, (_params, _fallible) in _tables.functions.items():
    globals()[_name] = _make(_name, _params, _fallible)
