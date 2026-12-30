"""The shapes the server and plugins share: the classes of the plugin API, made easier to write.
(What editors read is `types.pyi`, which `flint-plugin` makes.)"""

import _flint_tables as _tables
import flint_types as _raw
from componentize_py_types import Err, Ok

from . import _convert, _people, _spots

_NEEDED = type("Needed", (), {"__repr__": lambda self: "(needed)"})()
__all__ = ["EntityId", "Err", "Ok", *_tables.types]


class EntityId(int):
    """The number of an entity, as `server.spawn_entity(...)` gives it. It is asked what the entity is asked:
    `boss.add_effect("speed", "10s")`, and what it is like, `boss.health`. (server.py gives it that.)"""



def _missing(self, field):
    raise TypeError(f"{type(self).__name__} needs `{field}`")


def _more_of_an_item(self, more):
    for key, value in more.items():
        if (own := _convert.component_of(key, value)) is None:
            # (`_loop.trace` says what was meant.)
            raise TypeError(f"ItemStack.__init__() got an unexpected keyword argument {key!r}")
        self.components = _convert.with_components(self.components, own)


def _look_at(self, more):
    if set(more) != {"look_at"}:
        raise TypeError(f"CameraShot.__init__() got an unexpected keyword argument {next(key for key in more if key != 'look_at')!r}")
    self.at = _convert.towards(self.at, more["look_at"])


def _center(self, more):
    if set(more) != {"center"}:
        raise TypeError(f"Border.__init__() got an unexpected keyword argument {next(key for key in more if key != 'center')!r}")
    self.center_x, self.center_z = _convert.center_of(more["center"])


# `ItemStack("leather_boots", color="#ff0000", unbreakable=True)`: these are among its components.
_MORE = {"ItemStack": _more_of_an_item, "CameraShot": _look_at, "Border": _center}


def _init(cls, fields):
    """`__init__` with what is left out filled in, for a class whose fields all have to be given."""
    known = {"NEEDED": _NEEDED, "missing": _missing, "DIMENSIONS": _dimensions}
    params, lines = [], []
    for field, type, *left in fields:
        if not left:
            params.append(f"{field}=NEEDED")
            lines += [f"if {field} is NEEDED: missing(self, {field!r})", f"self.{field} = {field}"]
            continue
        value = left[0]
        if value is None or isinstance(value, (bool, int, float)) or type == "string" and isinstance(value, str):
            params.append(f"{field}={value!r}")
            lines.append(f"self.{field} = {field}")
        elif isinstance(value, str):
            known[f"is_{field}"] = _convert.convert(type, value, field)
            params.append(f"{field}=is_{field}")
            lines.append(f"self.{field} = {field}")
        else:
            params.append(f"{field}=None")
            if isinstance(value, dict) and "same_as" in value:
                filled = f"self.{value['same_as']}"
            else:
                known[f"new_{field}"] = lambda type=type, value=value, field=field: _convert.convert(type, value, field)
                filled = "[]" if value == [] else f"new_{field}()"
            lines.append(f"self.{field} = {filled} if {field} is None else {field}")
    if fields[0][0] == "dimension" and len(fields[0]) == 3:
        # In Python the dimension comes last: `BlockPos(1, 64, 3)`. The server gives it first.
        names = [field for field, *_ in fields[1:]]
        params.append(params.pop(0))
        lines.insert(0, f"if type({names[0]}) in DIMENSIONS: {', '.join([*names, 'dimension'])} = {', '.join([*names[1:], 'dimension', names[0]])}")
    if cls.__name__ in _MORE:
        params.append("**more")
        lines.append("if more: more_of(self, more)")
        known["more_of"] = _MORE[cls.__name__]
    source = f"def __init__(self, {', '.join(params)}):\n" + "".join(f"    {line}\n" for line in lines)
    exec(source, known)
    cls.__init__ = known["__init__"]
    cls.__init__.__qualname__ = f"{cls.__name__}.__init__"


class _Variant(type):
    """One of several things: `Dimension.OVERWORLD`, `Click.RunCommand('/spawn')`."""

    def __instancecheck__(cls, value):
        return type(value) in cls._cases

    def __getattr__(cls, name):
        raise AttributeError(f"{cls.__name__} has no {name}: it has {', '.join(n for n in vars(cls) if n[0] != '_')}")


_dimensions = set()


def _is_word(cls):
    """`player.game_mode == "survival"`: one of the words of an `enum` is as good as its text."""
    cls.__eq__ = lambda self, other: self is other or isinstance(other, str) and other.replace("-", "_").upper() == self._name_
    cls.__hash__ = lambda self: hash(self._name_.lower())
    cls.__str__ = lambda self: self._name_.lower()


def _is_dimension(one):
    """`player.location.dimension == "minecraft:the_nether"`, and as a text it is its id."""
    same = one.__eq__

    def equal(self, other):
        if not isinstance(other, str):
            return same(self, other)
        try:
            return same(self, _convert.convert("Dimension", other, "dimension"))
        except TypeError:
            return False  # (There is no such dimension.)

    one.__eq__, one.__str__ = equal, _convert.dimension_id


def _name(name, kind, of):
    if kind == "enum" or kind == "flags":
        cls = getattr(_raw, name)
        if kind == "enum":
            _is_word(cls)
    elif kind == "record":
        cls = getattr(_raw, name)
        if all(field[1] != "bytes" and field[1][0] not in ("list", "option") for field in of):
            names = [field for field, *_ in of]
            cls.__hash__ = lambda self: hash(tuple([getattr(self, field) for field in names]))
        if name == "Player":
            cls.__str__ = lambda self: self.name  # (`f"{player} left"`)
    else:
        members = {"_cases": set(), "__doc__": getattr(_raw, name).__doc__, "__module__": __name__}
        for case, raw, type in of:
            one = getattr(_raw, f"{name}_{raw}", None) or getattr(_raw, f"{name}_{raw}_")
            members["_cases"].add(one)
            members[case] = one if type else one()
            one.__qualname__ = f"{name}.{case}"
            one.__module__ = __name__
            if name == "Dimension":
                _is_dimension(one)
            if type:
                one.__hash__ = lambda self: hash((self.__class__, self.value))
            else:
                one.__repr__ = lambda self, text=f"{name}.{case}": text
                one.__hash__ = lambda self: hash(self.__class__)
                one.__reduce__ = lambda self, text=f"{name}.{case}": (_case, tuple(text.split(".")))
        cls = _Variant(name, (), members)
    cls.__module__ = __name__
    globals()[name] = cls


def _case(name, case):
    return getattr(globals()[name], case)


for _type, (_kind, _of) in _tables.types.items():
    _name(_type, _kind, _of)
_dimensions |= Dimension._cases  # noqa: F821
for _type, (_kind, _of) in _tables.types.items():
    if _kind == "record" and _of and any(len(field) == 3 for field in _of):
        _init(globals()[_type], _of)
for _type in ("Player", "Entity"):
    _people.give(_type, globals()[_type], [field for field, *_ in _tables.types[_type][1]])
del _type, _kind, _of
_spots.give(Location, BlockPos, Vec3)  # noqa: F821
