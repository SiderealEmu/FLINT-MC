"""What a plugin can be told of: `@on.join` before a function has it called whenever a player joins.
(What editors read is `on.pyi`, which `flint-plugin` makes.)"""

import inspect as _inspect

import _flint_tables as _tables

_handlers = {}
_known = {"enable": [], "disable": []} | {name: params for name, (_, params, _) in _tables.events.items()}
__all__ = list(_known)


def _make(name, params):
    def on(run):
        if not callable(run):
            raise TypeError(f"@on.{name} goes before a function")
        try:
            _inspect.signature(run).bind(*params)
        except TypeError:
            raise TypeError(f"`{getattr(run, '__name__', run)}` is for on.{name}, so it has to take ({', '.join(params)})") from None
        except ValueError:
            pass
        _handlers.setdefault(name, []).append(run)
        return run

    on.__name__ = on.__qualname__ = name
    return on


def __getattr__(name):
    from difflib import get_close_matches

    whole = name.removeprefix("on_")
    short = whole.removeprefix("player_")
    if short in _known:
        close = [short]
    elif others := _tables.others.get(whole) or _tables.others.get(short):
        close = ['@every(1) before a function' if one == "every" else one for one in others]
    else:
        close = get_close_matches(whole, __all__, 3) or [event for event in __all__ if whole in event][:4]
    raise AttributeError(f"there is no event `on.{name}`{f': did you mean {', '.join(close)}?' if close else ''}")


for _name, _params in _known.items():
    globals()[_name] = _make(_name, _params)
