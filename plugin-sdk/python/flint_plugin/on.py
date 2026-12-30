"""What a plugin can be told of: `@on.join` before a function has it called whenever a player joins.
(What editors read is `on.pyi`, which `flint-plugin` makes.)"""

import inspect as _inspect
from functools import wraps as _wraps

import _flint_project as _project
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


def _same(wanted, id):
    """Whether something with this id is what somebody wants: `"diamond_ore"`, `"my-plugin:ruby"`, `"wheat[age=7]"`."""
    if not isinstance(id, str):
        return False
    (kind, _, state), (id, _, now) = wanted.partition("["), id.partition("[")
    if kind != id and (":" in kind or id not in (f"minecraft:{kind}", f"{_own_id()}:{kind}")):
        return False
    return not state or set(state.rstrip("]").split(",")) <= set(now.rstrip("]").split(","))


def _own_id():
    from . import _about

    return _about._said.get("id") or _project.info.get("id")


def _fits(name, what, wanted):
    """Whether an event is about what somebody wants: `@on.block_break(block="diamond_ore")`."""
    known = _tables.about.get(name, {})
    if what in ("priority", "order", "ignore_cancelled", "ignore_canceled"):
        raise TypeError(f"on.{name}({what}=...): there are no priorities, and one Cancel is enough. A plugin that forbids things says `about(asked='first')`, one that only watches `about(asked='last')`")
    if what not in known:
        raise TypeError(f"on.{name} is told of everything: {f'only {", ".join(f"{one}=..." for one in known)} can say of which' if known else 'there is nothing in it to choose by'}")
    wanted = [wanted] if isinstance(wanted, str) else list(wanted)
    (at, how), hand = known[what], _known[name].index("hand") if "hand" in _known[name] else None

    def id_of(told):
        value = told[at]
        if how == "place":
            from . import server

            # (Who clicks a block does so with one hand, and then with the other.)
            return server.get_block(value) if value is not None and told[hand].name == "MAIN_HAND" else None
        if how == "held":
            value = value.held_item
        return value if how == "block" or value is None else value.kind if how == "mob" else value.id

    return lambda told: any(_same(one, id) for id in (id_of(told),) for one in wanted)


def _make(name, params):
    def on(run=None, /, **about):
        if run is None:
            # `@on.interact(item="stick")`: only what is done with a stick.
            fits = [_fits(name, what, wanted) for what, wanted in about.items() if wanted is not None]
            return lambda run: _heard(run, fits)
        if about:
            raise TypeError(f"what on.{name} is about goes behind it, and the function below: @on.{name}({', '.join(f'{what}={wanted!r}' for what, wanted in about.items())})")
        return _heard(run, ())

    def _heard(run, fits):
        if not callable(run):
            raise TypeError(f"@on.{name} goes before a function")
        fitted = _fitted(run, params)
        if fitted is None:
            told = f"({', '.join(params)}): it can take those of them that it needs" if params else "nothing: it cannot take anything"
            raise TypeError(f"`{getattr(run, '__name__', run)}` is for on.{name}, which tells it {told}")
        if fits:
            all_of_it = fitted

            @_wraps(run)
            def fitted(*told):
                return all_of_it(*told) if all(one(told) for one in fits) else None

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
