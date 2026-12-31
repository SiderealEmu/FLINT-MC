"""Everything a plugin can ask the server for. (What editors read is `server.pyi`, which
`flint-plugin` makes.)"""

import re
from functools import wraps

import _flint_tables as _tables
import flint_server as _raw
from componentize_py_types import Err as _Err

from . import _convert, _parts, _people, types as _types
from ._meant import belongs as _belongs, hint as _hint, only_said as _only_said

__all__ = list(_tables.functions)


class ServerError(Exception):
    """The server cannot do that; the text says why."""

    def __init__(self, message, kind="other"):
        super().__init__(message)
        self.kind = _convert.convert("ErrorKind", kind, "ServerError: kind")


# Whether this runs in a server, or is still being built.
_state = {"running": False}


def _too_early(name):
    raise RuntimeError(f"server.{name} was called while the plugin was being built. Nothing runs before `on.enable`: call it there or in an event"
        + ('. (At the top can stand `homes = storage.setdefault("homes", {})` and `homes = storage.table("homes", {})`)' if name.startswith("storage_") else ""))


# What is one value and not several: `give_item(player, ItemStack("diamond", 5))`.
_as_one = {"BlockPos": "(0, 64, 0)", "Location": "(0, 64, 0)", "Vec3": "(0, 64, 0)", "ItemStack": 'ItemStack("diamond", 5)', "Effect": 'Effect("speed", duration="10s")'}


def _too_many(name, params, values):
    names = ", ".join(param for param, *_ in params)
    one = next((_as_one[type] for (_, type, *_), value in zip(params, values) if isinstance(type, str) and type in _as_one and isinstance(value, (int, float, str))), None)
    hint = f": {one} is one value" if one else ""
    if not one and (whole := _whole(params)):
        parts = ", ".join(f"{field}=..." for field, *_ in _tables.types[whole[0]][1][:4])
        hint = f": {params[-1][0]} is one value, {whole[0]}({parts})"
    raise TypeError(f"{name} takes {len(params)} value{'' if len(params) == 1 else 's'} ({names}), not {len(values)}{hint}")


def _whole(params) -> tuple | None:
    """The record that a call takes last, and what it begins with, if that is a text. (Places are said in other ways.)"""
    type = params[-1][1] if params else None
    type = type[1] if isinstance(type, tuple) and type[0] == "option" else type
    if type == "Form":
        # (`player.show_form(title="Shop", buttons=["Buy"])`: which one it is is seen by what it has.)
        return type, None
    if not isinstance(type, str) or type in ("BlockPos", "Location", "Vec3") or _tables.types.get(type, ("",))[0] != "record":
        return None
    begins = _tables.types[type][1][0]
    return type, begins[0] if begins[1] == "string" else None


def _together(name, params, whole, values, own):
    """`give_item(player, "bread", 3)`, `add_effect(player, "speed", duration="10s")`, `show_toast(player, title="Hi", icon="bread")`:
    what the last value begins with can stand before the rest of it, and what is in it can be named."""
    (type, begins), count = whole, len(params)
    *before, first = values[:count]
    more = values[count:]
    if first is _nothing and not own:
        raise TypeError(f"{name} takes {params[-1][0]} as well: {', '.join(param for param, *_ in params)}")
    if isinstance(first, str) and begins or type == "ItemStack" and first is not _nothing:
        row = {"ItemStack": ["count"], "Effect": ["duration", "amplifier"]}.get(type, [])
        if len(more) == 1 and isinstance(more[0], dict):
            own, more = {**more[0], **own}, []
        elif len(more) <= len(row) and all(isinstance(one, (int, str)) for one in more):
            own, more = {**dict(zip(row, more)), **own}, []
        first = {begins: first} if isinstance(first, str) else _convert.with_more(first, own)
    if more:
        _too_many(name, params, values)
    if first is _nothing or first is None:
        return own
    if not isinstance(first, dict):
        raise TypeError(f"{name} got {next(iter(own))!r}: that belongs in the {params[-1][0]} itself, such as {_as_one.get(type, f'{type}(...)')}")
    return {**first, **own}


def _in_state(name, params, values, own) -> str:
    """`set_block(pos, "oak_stairs", facing="east")` is `"oak_stairs[facing=east]"`."""
    *_, block = values[:len(params)]
    more = values[len(params):]
    if len(more) == 1 and isinstance(more[0], dict):
        own, more = {**more[0], **own}, []
    if more:
        _too_many(name, params, values)
    if not isinstance(block, str):
        raise TypeError(f"{name}: block is {block!r}, not a text")
    kind, _, state = block.partition("[")
    said = [f"{key}={str(value).lower() if isinstance(value, bool) else value}" for key, value in own.items()]
    return f"{kind}[{','.join(filter(None, (state.rstrip(']'), *said)))}]" if state or said else kind


def _in_data(name, params, values, own):
    """`spawn_entity("zombie", at, name="Bob", health=40)`: what it is like can be named."""
    *_, data = values[:len(params)]
    if len(values) > len(params):
        _too_many(name, params, values)
    if data is _nothing and not own:
        raise TypeError(f"{name} takes {params[-1][0]} as well: {', '.join(param for param, *_ in params)}")
    if data is _nothing or data is None:
        return own
    if not isinstance(data, dict):
        raise TypeError(f"{name} got {next(iter(own))!r}: that belongs in the {params[-1][0]}, which is {data!r}")
    return {**data, **own}


def _as_place(at, values) -> list | None:
    """`player.teleport(0, 64, 0)`, `server.spawn_particle("flame", x, y, z, 5)`: a number alone is no place, so three of
    them can only be one."""
    values = [value for value in values if value is not _nothing]
    # (`server.drop_item(0, 64, 0, "bread")`: it can stand before what it is about.)
    for first in (at, at - 1):
        if 0 <= first <= len(values) - 3 - at + first and all(type(one) in (int, float) for one in values[first:first + 3]):
            return [*values[:first], tuple(values[first:first + 3]), *values[first + 3:]]
    return None


_nothing = object()


def _make(name, params, how):
    whole = _whole(params)
    stands = len(params) > 1 and params[-1][:2] == ("block", "string")
    likes = len(params) > 1 and params[-1][1] in ("snbt", ("option", "snbt"))
    known = {"in_state": _in_state, "in_data": _in_data, "too_many": _too_many, "as_place": _as_place, "together": _together, "whole": whole, "nothing": _nothing, "call": _people.changing(getattr(_raw, name)) if name in _tables.changes_them else getattr(_raw, name), "state": _state, "too_early": _too_early, "Again": _convert.Again, "Err": _Err, "ServerError": ServerError, "convert_all": _convert.convert_all, "params": params}
    said, given = [], []
    place = next((i for i, (_, type, *_) in enumerate(params) if type in ("BlockPos", "Location", "Vec3")), None)
    # (What was given behind a place, and what is as usual.)
    left_out = {param: left[0] for i, (param, _, *left) in enumerate(params) if left and place is not None and i > place}
    for i, (param, type, *left) in enumerate(params):
        said.append(f"{param}=nothing" if param in left_out else f"{param}={left[0]!r}" if left else f"{param}=nothing" if (whole or likes) and i == len(params) - 1 else param)
        known[f"to_{i}"] = _convert.converter_of(name, param, type)
        given.append(f"to_{i}({param}, None)")
    values = "".join(f"{param}, " for param, *_ in params)
    takes_own = whole or stands or likes
    lines = [
        f"def {name}({', '.join([*said, '*more', *(['**own'] if takes_own else [])])}):",
        *([f"    if type({params[place][0]}) in (int, float) and (all := as_place({place}, [{values}*more])): return {name}(*all{', **own' if takes_own else ''})"] if place is not None else []),
        *[f"    if {param} is nothing: {param} = {usual!r}" for param, usual in left_out.items()],
        f"    if more or own or {params[-1][0]} is nothing: {params[-1][0]} = together({name!r}, params, whole, [{values}*more], own)"
        if whole
        else f"    if more or own: block = in_state({name!r}, params, [{values}*more], own)"
        if stands
        else f"    if more or own or {params[-1][0]} is nothing: {params[-1][0]} = in_data({name!r}, params, [{values}*more], own)"
        if likes
        else f"    if more: too_many({name!r}, params, [{values}*more])",
        "    try:",
        f"        given = ({''.join(f'{one}, ' for one in given)})",
        "    except Again:",
        "        given = None",
        "    if given is None:",
        f"        given = convert_all({name!r}, params, ({values}))",
        "    if not state['running']:",
        f"        too_early({name!r})",
    ]
    if how:
        # (Nobody has to look first whether a player is still there: that is no error, but False. Where a value is asked for,
        # whoever goes on with it has to hear that there is none.)
        nothing = "False" if how == "done" or name == "damage" else "None"
        lines += ["    try:", f"        {'' if how == 'done' else 'return '}call(*given)", "    except Err as error:"]
        lines += [f"        if error.value.kind == 'gone': return {nothing}"] if how != "gives" else []
        lines += ["        raise ServerError(error.value.message, error.value.kind) from None", *(["    return True"] if how == "done" else [])]
    else:
        lines += ["    return call(*given)"]
    exec("\n".join(lines), known)
    made = known[name]
    made.__module__ = __name__
    return made


def __getattr__(name):
    # (`server.get_block(pos)`: as it was called before 0.157.)
    if now := _tables.before.get(name):
        return globals().get(now) or __getattr__(now)
    # (What the file names is what the server's owner is told that the plugin may do.)
    if name in _tables.unnamed:
        raise AttributeError(f"server.{name} was found nowhere in the plugin's code when it was built, so its file does not ask for it. Write the name out: server.{name}(...)")
    said = None if name.startswith("__") else _belongs(name) or _hint(name, __all__, _tables.instead)
    raise AttributeError(f"the server has no `{name}`{f': {said}' if said else ''}")


for _name, (_params, _how) in _tables.functions.items():
    globals()[_name] = _make(_name, _params, _how)
_people.everybody["Player"].ask, _people.everybody["Entity"].ask = get_player, get_entity  # noqa: F821


_levels = {"trace": "trace", "debug": "debug", "info": "info", "warn": "warn", "warning": "warn", "error": "error", "err": "error", "severe": "error", "fatal": "error"}


def _info(said):
    def log(level="info", message=None, *more):
        # (`server.log("Ready")`, `server.log("Players:", 5)`: as `print` does.)
        if message is None:
            return said("info", level)
        known = _levels.get(str(level).lower())
        if known and not more:
            return said(known, message)
        return said(known or "info", " ".join(map(str, (message, *more) if known else (level, message, *more))))

    return log


def _is_spot(value) -> bool:
    if isinstance(value, (tuple, list)):
        return len(value) >= 3 and all(isinstance(one, (int, float)) for one in value[:3])
    return hasattr(getattr(value, "location", value), "x")


def _there(call, only):
    at = 2 if call.__name__.endswith("_as") else 1

    def there(self, *values, **named):
        # (`player.play_sound("block.chest.open", pos)`, or the place first: somewhere else, and for them alone as well.)
        found = next((i for i, value in enumerate(values[: at + 1]) if _is_spot(value)), None)
        place = named.pop("at", self) if found is None else values[found]
        if found is not None:
            values = values[:found] + values[found + 1 :]
        return call(*values[:at], place, *values[at:], **named, **({"only": self} if only else {}))

    return there


def _slot_of(player, slot) -> int:
    """What players wear is in their slots."""
    return {"FEET": 36, "LEGS": 37, "CHEST": 38, "HEAD": 39, "OFF_HAND": 40}.get(slot.name) or held_slot(player)


def _with_ids(call):
    """Who is given only the id of somebody asks the same: `server.spawn_entity("zombie", at).add_effect("speed", "10s")`."""

    @wraps(call)
    def ask(*values, **named):
        given = call(*values, **named)
        return [_types.EntityId(one) for one in given] if isinstance(given, list) else None if given is None else _types.EntityId(given)

    return ask


def _now(name):
    def refused(id, value):
        raise AttributeError(_only_said(name))

    return property(int if name == "id" else lambda id: getattr(get_player(int(id)) or get_entity(int(id)), name, None), refused)


def _who(name):
    # (Their name, their UUID or where they are is what the call takes.)
    def ask(id, *values, **named):
        found = get_player(int(id)) or get_entity(int(id))
        if found is None:
            raise ServerError(f"{name}: nobody has the id {int(id)} (any more)", "gone")
        return getattr(found, name)(*values, **named)

    return ask


def _each(wear):
    def put(id, slot, item=None, *more, **named):
        if not isinstance(id, _types.Player):
            return wear(id, slot, item, *more, **named)
        return set_slot(id, _slot_of(id, _convert.convert("EquipmentSlot", slot, "set_equipment: slot")), item, *more, **named)

    def set_equipment(id, slot=None, *more, **named):
        # (`server.set_equipment(mob, head="iron_helmet", hand="bow")`: all of it at once.)
        if slot is None:
            slot, named = named, {}
        if not isinstance(slot, dict):
            return put(id, slot, *more, **named)
        return all([put(id, one, item, *more, **named) for one, item in slot.items()])

    return set_equipment


def _worn(worn):
    def equipment(id):
        if not isinstance(id, _types.Player):
            return worn(id)
        all = inventory(id)
        return [all[_slot_of(id, slot)] for slot in _types.EquipmentSlot]

    return equipment


def _by_any(get):
    # (`server.get_player(uuid)`, `server.get_player("Steve")`)
    def get_player(id):
        if not isinstance(id, str):
            return get(id)
        if re.fullmatch(r"[0-9a-fA-F]{8}-[0-9a-fA-F-]{27}", id):
            return player_by_uuid(id)
        return find_player(id) or (get(int(id)) if re.fullmatch("[0-9]+", id) else None)

    return get_player


def _in_column(highest):
    # (`server.highest_block(player)`: in the column where they stand.)
    def highest_block(dimension, *column, **named):
        if len(column) == 1 and not named and type(dimension) in (int, float):
            dimension, column = (dimension, 0, *column), ()  # (`server.highest_block(x, z)`: in the overworld, as any place without a dimension.)
        if column or named:
            return highest(dimension, *column, **named)
        at = _convert.convert("BlockPos", dimension, "highest_block: pos")
        return highest(at.dimension, at.x, at.z)

    return highest_block


def _by_name(set_time):
    # (`server.set_time_of_day("noon")`: as `/time set` has them.)
    named = {"day": 1000, "noon": 6000, "sunset": 12000, "night": 13000, "midnight": 18000, "sunrise": 23000}

    def set_time_of_day(ticks=None, *more, **own):
        return set_time(named.get(ticks, ticks) if isinstance(ticks, str) else ticks, *more, **own)

    return set_time_of_day


def _of_parts(send):
    def send_parts(*values, **named):
        if "parts" in named:
            return send(*values, **{**named, "parts": _parts.as_parts(named["parts"])})
        return send(*values[:-1], *(_parts.as_parts(one) for one in values[-1:]), **named)

    return send_parts


def _of_words(say, in_parts: str):
    # (`player.send_message({"text": "[yes]", "click_event": {...}})`; and a list of texts is so many lines.)
    def send_message(*values, **named):
        if in_parts == "broadcast_parts" and len(values) > 1:
            node = repr(values[1]) if isinstance(values[1], str) and "." in values[1] else "node"
            raise TypeError(f"broadcast takes 1 value, the message, and everybody reads it. For some alone: for p in server.online_players(): if p.has_permission({node}): p.send_message(message)")
        message = named["message"] if "message" in named else values[-1] if values else None
        if type(message) is str:
            return say(*values, **named)

        def to(send, one, name="message"):
            if "message" in named:
                return send(*values, **{key: own for key, own in named.items() if key != "message"}, **{name: one})
            return send(*values[:-1], one, **named)

        if (pieces := _parts.clickable(message)) is not None:
            return to(globals().get(in_parts) or __getattr__(in_parts), pieces, "parts")
        if isinstance(message, (list, tuple)) and message and all(isinstance(line, str) for line in message):
            done = [to(say, line) for line in message]
            return None if in_parts == "broadcast_parts" else all(done)
        return say(*values, **named)

    return send_message


def _hides(hide):
    # (`other.hide_player(player)`, as others have it, would hide the other one from everybody.)
    def hide_player(player, seen_by=None, *, only=None):
        if isinstance(seen_by, (int, _types.Player, _types.Entity)) or isinstance(seen_by, str) and re.fullmatch(r"[0-9a-fA-F]{8}-[0-9a-fA-F-]{27}", seen_by):
            raise TypeError("hide_player hides the player it is called on, `player.hide_player()`, from everybody but who has the permission `seen_by`, or but for some: `player.hide_player(only=[friend])`. From some alone they are hidden with `player.keep_out_of_view([other.uuid])`")
        return hide(player, seen_by if only is None else only if isinstance(only, (list, tuple, set)) else [only])

    return hide_player


if "hide_player" in globals():
    hide_player = _hides(globals()["hide_player"])
for _say, _in_parts in (("send_message", "send_parts"), ("broadcast", "broadcast_parts")):
    if _in_parts in globals():
        globals()[_in_parts] = _of_parts(globals()[_in_parts])
    if _say in globals():
        globals()[_say] = _of_words(globals()[_say], _in_parts)
if "set_time_of_day" in globals():
    set_time_of_day = _by_name(globals()["set_time_of_day"])
if "highest_block" in globals():
    highest_block = _in_column(globals()["highest_block"])
if "get_player" in globals():
    get_player = _by_any(globals()["get_player"])
if "log" in globals():
    log = _info(globals()["log"])
if "set_equipment" in globals():
    set_equipment = _each(globals()["set_equipment"])
if "equipment" in globals():
    equipment = _worn(globals()["equipment"])

for _name in _tables.ids:
    if _name in globals():
        globals()[_name] = _with_ids(globals()[_name])

# Players and entities are asked themselves: `player.send_message("hi")` is `server.send_message(player, "hi")`.
for _of, _calls in _tables.theirs.items():
    for _brief, _name in _calls.items():
        for _one in (_name, _brief, *(was for was, now in _tables.before.items() if now == _name)):
            if not hasattr(getattr(_types, _of), _one):
                setattr(getattr(_types, _of), _one, globals()[_name])
    # (`player.play_sound("block.bell.use")` is heard where they are, and by them alone; that of a mob by everybody near.)
    for _name in _tables.there:
        setattr(getattr(_types, _of), _name, _there(globals()[_name], _of == "Player"))
        setattr(_types.EntityId, _name, _who(_name))
# (What both are asked is as an entity is asked.)
for _of in ("Player", "Entity"):
    for _brief, _name in _tables.theirs.get(_of, {}).items():
        for _one in (_name, _brief, *(was for was, now in _tables.before.items() if now == _name)):
            setattr(_types.EntityId, _one, globals()[_name] if _tables.functions[_name][0][0][1] == "s32" else _who(_one))
    # (`boss.health`: what they are like now, and None once they are gone.)
    for _name, *_ in _tables.types[_of][1]:
        setattr(_types.EntityId, _name, _now(_name))
