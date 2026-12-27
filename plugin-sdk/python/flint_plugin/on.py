"""What a plugin can be told of: `@on.join` before a function has it called whenever a player joins.
(What editors read is `on.pyi`, which `flint-plugin` makes.)"""

import inspect as _inspect
from functools import wraps as _wraps

import _flint_tables as _tables

_handlers = {}
_known = {"enable": [], "disable": []} | {name: params for name, (_, params, _) in _tables.events.items()}
__all__ = list(_known)


def _fitted(run, params):
    """The function as one that takes everything an event tells (`params`). It gets what it names, in whatever order,
    and what it calls something else is the next of the rest. None: it wants what there is not."""
    try:
        signature = _inspect.signature(run)
    except ValueError:
        return run
    takes = [one for one in signature.parameters.values() if one.kind in (one.POSITIONAL_ONLY, one.POSITIONAL_OR_KEYWORD, one.KEYWORD_ONLY)]
    try:
        signature.bind(*params)
        if all(one.name not in params or i < len(params) and params[i] == one.name for i, one in enumerate(takes)):
            return run
    except TypeError:
        pass
    if [one.name for one in takes] in (["e"], ["ev"], ["evt"], ["event"]):
        return None
    rest = [i for i, name in enumerate(params) if all(one.name != name for one in takes)]
    first, named = [], {}
    for one in takes:
        if one.name in params:
            at = params.index(one.name)
        elif one.default is not one.empty:
            continue
        elif rest:
            at = rest.pop(0)
        else:
            return None
        if one.kind is one.POSITIONAL_ONLY:
            first.append(at)
        else:
            named[one.name] = at

    @_wraps(run)
    def fitted(*told):
        return run(*(told[at] for at in first), **{name: told[at] for name, at in named.items()})

    return fitted


def _make(name, params):
    def on(run):
        if not callable(run):
            raise TypeError(f"@on.{name} goes before a function")
        fitted = _fitted(run, params)
        if fitted is None:
            told = f"({', '.join(params)}): it can take those of them that it needs" if params else "nothing: it cannot take anything"
            raise TypeError(f"`{getattr(run, '__name__', run)}` is for on.{name}, which tells it {told}")
        _handlers.setdefault(name, []).append(fitted)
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
