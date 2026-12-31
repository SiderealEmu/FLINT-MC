"""What a plugin says, made into exactly what the server takes: shorter ways to say a thing are
spelled out, and whatever cannot be meant is told in words. (A wrong value that got past here could
stop the plugin.)"""

import json
import math
import re
from collections.abc import Mapping
from copy import copy

import _flint_tables as tables
import flint_types as raw
from componentize_py_types import Err, Ok

from ._parts import are_words, in_codes
from ._shapes import Wrongs, amounts, as_block, as_item, as_pool, fields_of, in_entry, placed

# Where a value belongs is worked out only when something is wrong with it: the first time round
# `where` is None.


class Again(Exception):
    pass


def shown(value) -> str:
    """A value as an error message shows it."""
    text = repr(value)
    return text if len(text) <= 60 else f"{text[:60]}..."


# A number that stands for a player or another entity, as the names of these say.
people = ("player", "viewer", "only")
entities = ("attacker", "entity", "id", "ignore", "owner", "shooter", "target", "vehicle", "who")


def _to_all(value: str) -> str | None:
    """Who writes `"@a"` as in a command, or `"all"`."""
    if value.lower() in ("@a", "all", "everyone", "everybody", "*"):
        return "for player in server.online_players(): ... goes through all of them"
    return f"server.select({value!r}, at) says whom it means" if re.match("@[a-z]", value) else None


def someone(where, value) -> str:
    """What belongs where a number does: `give_item: player` is a player."""
    name = "player" if (where or "").startswith("get_player: id") else re.sub(r"\[\d+\]$", "", (where or "").rpartition(" ")[2])
    if name not in people and name not in entities:
        return "a whole number"
    wanted = "a player or its id" if name in people else "an entity or its id"
    if isinstance(value, (list, tuple, set)):
        return f"{wanted}, and one at a time: for one in those: ..."
    if not isinstance(value, str):
        return wanted
    if to_all := _to_all(value):
        return f"{wanted}: {to_all}"
    uuid = len(value) == 36 and value.count("-") == 4
    if uuid and where.startswith("statistic:"):
        return f"{wanted}: server.statistic_of(uuid, ...) says it of anybody by their UUID"
    each = f". And {where.split(':')[0]} is for one of them: for player in server.online_players(): ... goes through all" if name in people and name != "only" and not uuid and not where.startswith("get_player") else ""
    return f"{wanted}: ask server.{('player_by_uuid' if name in people else 'entity_by_uuid') if uuid else 'find_player'}(...) for it{each}"


def wrong(where, wanted: str, value):
    if where is None:
        raise Again
    raise TypeError(f"{where} is {shown(value)}, not {wanted}")


def inside(where, name: str):
    return None if where is None else f"{where}.{name}"


def some(names) -> str:
    names = [str(name) for name in names]
    return ", ".join(names[:12]) + ("..." if len(names) > 12 else "")


_LONG = {"t": 1, "s": 20, "m": 1200, "h": 72_000, "d": 1_728_000, "w": 12_096_000}
_PART = r"\d+(?:\.\d+)?\s*[tsmhdw]"
A_TIME = "a time such as '30s', '10m' or '1h 30m'"


def in_ticks(time: str) -> int | None:
    """The ticks in `"1h 30m"`; None for what is no time."""
    if re.fullmatch(rf"\s*(?:{_PART}\s*)+", time):
        return round(sum(float(part[:-1]) * _LONG[part[-1]] for part in re.findall(_PART, time)))


def spelled(name: str) -> str:
    """`main-hand`, `main_hand` and `MAIN_HAND` are the same."""
    return name.replace("-", "_").upper()


# ----- numbers, texts, files -----


# Colours by their names: those of the chat, and the dyes' for what the chat does not have.
COLOURS = {
    "black": 0x000000, "darkblue": 0x0000AA, "darkgreen": 0x00AA00, "darkaqua": 0x00AAAA, "darkred": 0xAA0000, "darkpurple": 0xAA00AA, "gold": 0xFFAA00, "gray": 0xAAAAAA, "darkgray": 0x555555,
    "blue": 0x5555FF, "green": 0x55FF55, "aqua": 0x55FFFF, "red": 0xFF5555, "lightpurple": 0xFF55FF, "yellow": 0xFFFF55, "white": 0xFFFFFF,
    "orange": 0xF9801D, "magenta": 0xC74EBD, "lightblue": 0x3AB3DA, "lime": 0x80C71F, "pink": 0xF38BAA, "lightgray": 0x9D9D97, "cyan": 0x169C9C, "purple": 0x8932B8, "brown": 0x835432,
}  # fmt: skip
# What is dyed is as red as that dye.
DYES = {**COLOURS, "black": 0x1D1D21, "blue": 0x3C44AA, "green": 0x5E7C16, "red": 0xB02E26, "yellow": 0xFED83D, "white": 0xF9FFFE, "gray": 0x474F52}
A_COLOUR = "a colour: 'red', '#ff8800' or 0xFF8800"


def colour_of(value, named=COLOURS) -> int | None:
    """`"#ff8800"`, `"gold"` and `"light blue"` as the number of that colour. None: it is none."""
    if not isinstance(value, str):
        return None
    if re.fullmatch("#[0-9a-fA-F]{6}", value):
        return int(value[1:], 16)
    return named.get(re.sub("[-_ ]", "", value.lower()).replace("grey", "gray"))


SLOTS = ": 0 to 8 are the hotbar (server.held_slot(player) is in the hand), 9 to 35 the rest, 36 to 39 the armor from the feet to the head, 40 the other hand"


def whole(least: int, most: int, entity: bool = False):
    def to(value, where):
        if type(value) is not int:
            if isinstance(value, int) and not isinstance(value, bool):
                value = int(value)
            # (`color="#ff8800"`, `color="gold"`)
            elif isinstance(value, str) and where is not None and where.endswith("color"):
                given, value = value, colour_of(value)
                if value is None:
                    wrong(where, A_COLOUR, given)
            elif isinstance(value, float) and value.is_integer():
                value = int(value)
            # A player or an entity stands for its number.
            elif entity and type(getattr(value, "id", None)) is int:
                value = value.id
            else:
                wrong(where, someone(where, value) if entity else "a whole number" + (SLOTS if where == "set_slot: slot" else ""), value)
        if not least <= value <= most:
            wrong(where, f"a whole number from {least} to {most}", value)
        return value

    return to


def number(value, where):
    if type(value) is float and value == value:
        return value
    if not isinstance(value, (int, float)) or isinstance(value, bool) or value != value:
        wrong(where, "a number", value)
    return float(value)


def boolean(value, where):
    if type(value) is not bool:
        wrong(where, "True or False", value)
    return value


def in_json(value, where) -> str:
    try:
        return json.dumps(value, ensure_ascii=False)
    except (TypeError, ValueError):
        return wrong(where, "something JSON can say", value)


# Where words can stand that have colours: a message, a title, the name of an item, a line under it.
_OF_WORDS = re.compile(r"\b(message|title|subtitle|name|display_name|lore|text|label|description|body|prefix|suffix|motd|lines|reason|header|footer|hover|pages|placeholder)(\[\d+\])?$")


def text(value, where):
    if type(value) is not str:
        if isinstance(value, str):
            value = str(value)
        elif are_words(value):
            # (`{"text": "Hi", "color": "gold"}` is words, where words belong.)
            if where is None:
                raise Again
            value = in_codes(value) if _OF_WORDS.search(where) else in_json(value, where)
        elif isinstance(value, (Mapping, list, tuple, bool)):
            value = in_json(value, where)
        elif isinstance(value, (int, float, Exception)):
            value = str(value)
        else:
            wrong(where, "a text", value)
    # (Half of a character is no text elsewhere.)
    return value if value.isascii() else value.encode("utf-8", "replace").decode()


def called_here(name: str, key: str) -> str | None:
    """What to write for something a record has under another name. (Most of what an item can have is in its components.)"""
    own = tables.otherwise.get(name, {}).get(key.lower().replace("_", "").replace("-", ""))
    if own is None and name == "CustomItem":
        # (`tool=ToolSpec(...)`, and what only one of these parts has.)
        parts = {"traits": "ItemTraits", **{case.lower(): type for case, _, type in tables.types["ItemBehaviour"][1] if type in tables.types}}
        of = [(part, type) for part, type in parts.items() if key == part or key in fields_of(type)]
        if len(of) == 1:
            ((part, type),) = of
            return f"{'traits' if part == 'traits' else 'behaviour'}={type}({'' if key == part else f'{key}='}...)"
    if own is None or isinstance(own, str):
        return own
    ((field, value),) = own.items() if name != "ItemStack" else (("components", own),)
    # (`tool` of an item is a case of its `behaviour`.)
    if (short := tables.speaks.get(name)) and field not in [field for field, *_ in tables.types[name][1]]:
        field, value = short, own
    return f"{field}={value!r}"


def meant_by(name: str, key: str, names) -> str:
    """What to say to somebody who wrote `key` for something that a record has under one of these `names`."""
    own = called_here(name, key)
    if own and " " in own and "=" not in own.split(" ")[0]:
        return own
    from difflib import get_close_matches

    meant = [own] if own else get_close_matches(key, names, 1)
    return f"{f'did you mean {meant[0]}? It' if meant else 'it'} can have {some(names)}"


def _as_sample(sample, value):
    """`value` where an item's component is written like `sample`: `0xFF0000`, `{"potion": "strength"}`. None: it is something else."""
    number = lambda one: isinstance(one, (int, float)) and not isinstance(one, bool)
    alike = lambda one: type(value) is type(one) or number(value) and number(one)
    if isinstance(sample, (list, tuple)):
        return value if isinstance(value, (list, tuple)) else [value] if alike(sample[0]) and not isinstance(value, Mapping) else None
    if not isinstance(sample, Mapping):
        if type(sample) is int and isinstance(value, str) and re.fullmatch("#[0-9a-fA-F]{6}", value):
            return int(value[1:], 16)
        return value if alike(sample) else None
    if isinstance(value, Mapping):
        return value
    if not sample:
        return {} if value is True else None
    ((only, inner), *more) = sample.items()
    own = None if more else _as_sample(inner, value)
    return None if own is None else {only: own}


def component_of(key: str, value):
    """What `unbreakable=True` of an item is among its components, where most of what it can have is: a dict. None: it is something else."""
    word = key.lower().replace("_", "").replace("-", "")
    sample = tables.otherwise.get("ItemStack", {}).get(word)
    if sample is None or isinstance(sample, str):
        return None
    ((component, like),) = sample.items()
    if component == "unbreakable" and value is False:
        return {}
    # (Data of its own has names. What other servers call flags and textures is something else here.)
    if not isinstance(value, Mapping) if component == "custom_data" else isinstance(like, Mapping) and "hidden_components" in like or word == "texture":
        return None
    own = _as_sample(like, value if component != "dyed_color" or (dyed := colour_of(value, DYES)) is None else dyed)
    return None if own is None else {f"minecraft:{component}": own}


def with_components(has, own: dict):
    """The components of an item, and more of them."""
    if not own:
        return has
    if isinstance(has, str):
        return f"{{{','.join(filter(None, (has.strip()[1:-1], in_data(own)[1:-1])))}}}"
    return {**(has or {}), **own}


def as_item_stack(value: dict, names) -> dict:
    """`{"id": "leather_boots", "color": "#ff0000", "unbreakable": True}`: components can stand beside the rest."""
    own = {key: found for key, one in value.items() if key not in names and (found := component_of(str(key), one)) is not None}
    if not own:
        return value
    all = {name: one for found in own.values() for name, one in found.items()}
    return {**{key: one for key, one in value.items() if key not in own}, "components": with_components(value.get("components"), all)}


def with_pictures(form, where):
    """A button can have its picture beside it: `{"text": "Sword", "picture": "iron_sword"}`."""
    has = form if isinstance(form, dict) else vars(form)
    buttons = has.get("buttons")
    if not isinstance(buttons, (list, tuple)) or not any(isinstance(button, Mapping) for button in buttons):
        return form
    texts, pictures = [], list(has.get("pictures") or ())
    pictures += [None] * (len(buttons) - len(pictures))
    for i, button in enumerate(buttons):
        if isinstance(button, Mapping):
            if odd := [key for key in button if key not in ("text", "picture")]:
                if where is None:
                    raise Again
                raise not_there("Button", odd[0], button[odd[0]], f"{where}.buttons[{i}]", ("text", "picture"))
            pictures[i] = button.get("picture") or pictures[i]
            button = button.get("text")
        texts.append(button)
    return raw.ButtonForm(**{**has, "buttons": texts, "pictures": pictures})


def in_data(value) -> str:
    """Data as the game writes it (SNBT), of what a plugin has as a dict."""
    if isinstance(value, bool):
        return "1b" if value else "0b"
    if isinstance(value, int):
        return str(value) if -(1 << 31) <= value < 1 << 31 else f"{value}L"
    if isinstance(value, Mapping):
        return f"{{{','.join(f'{json.dumps(str(name), ensure_ascii=False)}:{in_data(one)}' for name, one in value.items() if one is not None)}}}"
    if isinstance(value, (list, tuple)):
        return f"[{','.join(in_data(one) for one in value if one is not None)}]"
    return json.dumps(value if isinstance(value, float) else str(value), ensure_ascii=False)


def game_data(value, where):
    return in_data(value) if isinstance(value, Mapping) else value if type(value) is str else wrong(where, "the game's data, as a dict or a text", value)


def character(value, where):
    if not isinstance(value, str) or len(value) != 1:
        wrong(where, "one character", value)
    return value


def data(value, where):
    if type(value) is bytes:
        return value
    if isinstance(value, (bytearray, memoryview)):
        return bytes(value)
    if isinstance(value, str):
        if re.fullmatch(r"[^\s{}<>]+\.(png|jpe?g|gif|webp|ogg|mp3|wav|nbt)", value, re.I):
            # (Only what a plugin adds: a word to a web page may look like that.)
            if where is None:
                raise Again
            if re.match(r"content\b", where):
                raise TypeError(f"{where} is {value!r}, the name of a file: file({value!r}) is what is in it")
        return value.encode("utf-8", "replace")
    if isinstance(value, (Mapping, list, tuple)):
        return in_json(value, where).encode()
    return wrong(where, "a file, as bytes or a text", value)


simple = {
    **{f"{sign}{bits}": whole(*((0, (1 << bits) - 1) if sign == "u" else (-(1 << bits - 1), (1 << bits - 1) - 1)), entity=(sign, bits) == ("s", 32)) for sign in "us" for bits in (8, 16, 32, 64)},
    "f32": number,
    "f64": number,
    "bool": boolean,
    "string": text,
    "snbt": game_data,
    "char": character,
    "bytes": data,
}
bounds = {"u16": (0, 0xFFFF), "u32": (0, 0xFFFFFFFF), "s32": (-(1 << 31), (1 << 31) - 1), "u64": (0, (1 << 64) - 1), "s64": (-(1 << 63), (1 << 63) - 1)}


# ----- several of something -----


def share_of(of):
    """How likely or how often something is can stand in it, and is 1 when it does not:
    `{"id": "speed", "duration": "10s", "chance": 0.5}` for `({"id": "speed", "duration": 200}, 0.5)`."""
    fits = type(of) is tuple and of[0] == "tuple" and len(of) == 3 and type(of[1]) is str and of[1] in tables.types
    return {"f32": "chance", "u32": "weight"}.get(of[2]) if fits else None


class Named(dict):
    """A dict that stood under its name."""


def under_names(of: str, value) -> list[dict] | None:
    """What has a name and more to it can stand under its name: `items={"ruby": {"texture": ...}}`."""
    kind, fields = tables.types.get(of, ("", ()))
    if kind != "record" or len(fields) < 3 or tuple(fields[0][:2]) != ("name", "string") or not isinstance(value, Mapping):
        return None
    # (`items={"ruby": "item/emerald"}`)
    sole = {"CustomItem": "texture", "CustomBlock": "texture", "CustomSound": "files"}.get(of)
    if all(name in [field for field, *_ in fields] for name in value) or not all(isinstance(one, (Mapping, str, bytes) if sole else Mapping) for one in value.values()):
        return None
    return [Named({"id" if of in TITLED else "name": str(name), **(one if isinstance(one, Mapping) else {sole: one})}) for name, one in value.items()]


def by_names(of: str, value) -> list[dict] | None:
    """What has a name and one thing more can be a dict: `{"sharpness": 5}`, `{0: "diamond"}`."""
    kind, fields = tables.types.get(of, ("", ()))
    if kind != "record" or len(fields) != 2 or fields[0][1] not in ("string", "u32") or not isinstance(value, Mapping):
        return None
    name, it = (field for field, *_ in fields)
    if name in value or it in value:
        return None
    # (`icons={"coin": {"texture": "gold_nugget"}}` as well, as items have it.)
    return [{name: key, it: one[it] if isinstance(one, Mapping) and [*one] == [it] else one} for key, one in value.items()]


def list_of(of):
    to = converter(of)
    share = share_of(of)
    pairs = type(of) is tuple and of[0] == "tuple" and len(of) == 3 and not share
    least, most = bounds.get(of, (0, -1)) if type(of) is str else (0, -1)
    # One alone is a list of one: `lore="Shiny"`.
    named = type(of) is str and of in tables.types
    alone = (str, Mapping, getattr(raw, of)) if named else (Mapping, getattr(raw, of[1])) if share else str if of == "string" else (str, bytes, bytearray, memoryview) if of == "bytes" else ()
    fields = tables.types[of][1] if named and tables.types[of][0] == "record" else ()
    by_name = [field for field, *_ in fields] if len(fields) == 2 and fields[0][1] in ("string", "u32") else None
    # Slots, some of them empty: `{0: "iron_sword", 39: "iron_helmet"}`.
    slots = type(of) is tuple and of[0] == "option"

    def convert(value, where):
        if type(value) is not list:
            if named and (under := under_names(of, value) or by_names(of, value)):
                value = under
            elif pairs and isinstance(value, Mapping):
                value = list(value.items())
            elif slots and isinstance(value, Mapping) and all(type(slot) is int and 0 <= slot < 1000 for slot in value):
                value = [value.get(slot) for slot in range(max(value, default=-1) + 1)]
            elif isinstance(value, alone):
                value = [value]
            elif isinstance(value, (str, bytes, Mapping)):
                wrong(where, "a list", value)
            else:
                try:
                    value = list(value)
                except TypeError:
                    wrong(where, "a list", value)
        if by_name:
            value = [dict(zip(by_name, one)) if type(one) is tuple and len(one) == 2 else one for one in value]
        # (Many numbers are looked at all at once.)
        if least <= most and value and set(map(type, value)) == {int} and min(value) >= least and max(value) <= most:
            return value
        return each(value, None if where is None else [f"{where}.{one.get('id', one.get('name'))}" if type(one) is Named else f"{where}[{i}]" for i, one in enumerate(value)])

    def each(value, wheres):
        if wheres is None:
            return [to(one, None) for one in value]
        out, wrongs = [], Wrongs()
        for one, where in zip(value, wheres):
            with wrongs:
                out.append(to(one, where))
        wrongs.tell()
        return out

    return convert


def time_of(of):
    to = converter(of)

    def convert(value, where):
        # (An effect that never runs out: `-1` in the game.)
        if of == "s32" and (value == math.inf or isinstance(value, str) and value.lower() in ("infinite", "infinity", "forever", "permanent")):
            return -1
        if isinstance(value, str):
            if (ticks := in_ticks(value)) is None:
                wrong(where, f"a number of ticks or {A_TIME}" + (', or "infinite"' if of == "s32" else ""), value)
            return to(ticks, where)
        return to(value, where)

    return convert


def option_of(of):
    to = converter(of)
    return lambda value, where: None if value is None else to(value, where)


def tuple_of(*of):
    all = [converter(one) for one in of]
    share = share_of(("tuple", *of))

    def convert(value, where):
        if share and not isinstance(value, (tuple, list)):
            much = 1
            if isinstance(value, Mapping):
                value = dict(value)
                much = value.pop(share, 1)
            return (all[0](value, where), all[1](much, inside(where, share)))
        if not isinstance(value, (tuple, list)) or len(value) != len(all):
            wrong(where, f"{len(all)} values", value)
        return tuple([to(one, where and f"{where}[{i}]") for i, (to, one) in enumerate(zip(all, value))])

    return convert


def result_of(ok, err):
    to = {Ok: ok and converter(ok), Err: err and converter(err)}

    def convert(value, where):
        if type(value) not in to:
            wrong(where, "Ok(...) or Err(...)", value)
        inner = to[type(value)]
        return type(value)(inner(value.value, inside(where, "value")) if inner else None)

    return convert


several = {"list": list_of, "time": time_of, "option": option_of, "tuple": tuple_of, "result": result_of}


# ----- the API's own types -----


def place(value, count: int):
    """The numbers of a place, however it is said: `(1, 64, 3)`, or anything with an x, y and z."""
    if isinstance(value, (tuple, list)):
        return value if len(value) == count else None
    names = "xyz" if count == 3 else "xz"
    return [getattr(value, name) for name in names] if all(hasattr(value, name) for name in names) else None


def in_block(value):
    return math.floor(value) if type(value) is float and math.isfinite(value) else value


def as_place(name: str, count: int):
    def convert(value):
        # (A player or an entity is where it was seen.)
        if count == 3 and not hasattr(value, "x"):
            value = getattr(value, "location", value)
        elsewhere = getattr(value, "dimension", None)
        # (`(1, 64, 3, "nether")` says where as well.)
        if isinstance(value, tuple) and len(value) == count + 1 and name != "Vec3":
            *value, elsewhere = value
        at = place(value, count)
        if at is None:
            return None
        return getattr(raw, name)(*at) if name == "Vec3" or elsewhere is None else getattr(raw, name)(*at, dimension=elsewhere)

    return convert


def towards(at, to):
    """Where a camera at `at` looks if it looks at `to`: `CameraShot((0, 80, 0), look_at=player)`."""
    at, to = (convert("Location", one, f"CameraShot: {name}") for name, one in (("at", at), ("look_at", to)))
    return at.facing(to)


def center_of(value) -> tuple:
    """`center=(0, 0)` of a border, or a place, as its two numbers."""
    if isinstance(value, (tuple, list)) and len(value) == 2:
        return tuple(value)
    at = convert("Location", value, "Border: center")
    return at.x, at.z


def as_shot(value: dict) -> dict:
    if "look_at" not in value or "at" not in value:
        return value
    return {**{key: own for key, own in value.items() if key != "look_at"}, "at": towards(value["at"], value["look_at"])}


def as_border(value: dict) -> dict:
    if "center" not in value:
        return value
    x, z = center_of(value["center"])
    return {"center_x": x, "center_z": z, **{key: own for key, own in value.items() if key != "center"}}


# Where something cooks, and how many times as long it takes in a furnace: `cook_ticks` is said for that.
COOKING = {"smelting": ("furnace", 1), "blasting": ("blast-furnace", 2), "smoking": ("smoker", 2), "campfire_cooking": ("campfire", 1 / 3)}
RECIPES = ["shaped", "shapeless", "stonecutting", "smithing", "brewing", *COOKING]


def bottled(what) -> dict:
    """`"awkward_potion"` is a bottle with that in it."""
    found = re.fullmatch(r"(?:minecraft:)?(?:(awkward|thick|mundane|water)|(?!splash_|lingering_)(\w+)_potion)", what) if isinstance(what, str) else None
    return {"bottle": "potion", "potion": found[1] or found[2]} if found else {"bottle": what}


def as_recipe(value: dict) -> dict:
    """A recipe as the game's files have it: `{"type": "shaped", "pattern": ..., "key": ..., "result": {"id": "ruby", "count": 2}}`.
    `type` can be left out."""

    def of(one):
        # (`{"item": "stick"}`, `{"tag": "planks"}`: an ingredient as older files have it.)
        return one.get("item") or (f"#{one['tag']}" if "tag" in one else one) if isinstance(one, Mapping) else one

    value = {key: own for key, own in value.items() if key not in ("category", "group", "show_notification")}
    if "result" in value and "output" not in value:
        value["output"] = value.pop("result")
    if isinstance(made := value.get("output"), Mapping) and made and set(made) <= {"id", "item", "count"}:
        value |= {"output": made.get("id", made.get("item")), **({"count": made["count"]} if "count" in made else {})}
    # (`{"shaped": ["##"], "key": {...}}`, `{"smelting": "ruby_ore"}`)
    if isinstance(value.get("shaped"), (list, tuple)):
        value["pattern"] = value.pop("shaped")
    if isinstance(value.get("smithing"), (list, tuple)):
        value |= {"type": "smithing", "ingredient": value.pop("smithing")}
    if isinstance(value.get("brewing"), str):
        value |= {"type": "brewing", "bottle": value.pop("brewing")}
    for kind in COOKING:
        if kind in value and "type" not in value:
            own = value.pop(kind)
            value |= {"type": kind, **(own if isinstance(own, Mapping) and not {"item", "tag"} & set(own) else {"ingredient": own})}
    # (Others call them `shape` and `keys`.)
    for ours, theirs in (("pattern", "shape"), ("key", "keys")):
        if ours not in value and isinstance(value.get(theirs), (list, tuple, Mapping)):
            value[ours] = value.pop(theirs)
    kind = value.pop("type", None) or ("shaped" if "pattern" in value else "shapeless" if "ingredients" in value else None)
    if kind is None:
        return value
    if (kind := re.sub("^(minecraft:)?crafting_(?=shap)|^minecraft:|_transform$", "", str(kind))) not in RECIPES:
        raise TypeError(f"content.recipes: {kind!r} is none of {some(RECIPES)}, which a recipe's type can be")
    if kind == "shaped":
        key = value.pop("key", None) or value.pop("ingredients", {})
        value["shaped"] = {"pattern": value.pop("pattern", ()), "key": {sign: of(one) for sign, one in key.items()} if isinstance(key, Mapping) else key}
    elif kind == "shapeless":
        value["shapeless"] = [of(one) for one in value.pop("ingredients", ())]
    elif kind == "smithing":
        parts, those = ("template", "base", "addition"), value.pop("ingredient", None) or value.pop("ingredients", ())
        value |= dict(zip(parts, those if isinstance(those, (list, tuple)) else ()))
        value["smithing"] = {part: of(value.pop(part)) for part in parts if part in value}
    elif kind == "brewing":
        bottle = next((value.pop(key) for key in ("bottle", "input") if key in value), None)
        reagent = next((of(value.pop(key)) for key in ("reagent", "ingredient") if key in value), None)
        value["brewing"] = {**bottled(bottle), "reagent": reagent, **{key: value.pop(key) for key in ("potion", "makes_potion") if key in value}}
    else:
        own = of(value.pop("ingredient", None) or value.pop("input", None))
        if kind == "stonecutting":
            return value | {"stonecutting": own}
        station, times = COOKING[kind]
        time = value.pop("cookingtime", None) or value.pop("time", None)
        for ours, theirs in (("experience", "xp"),):
            if theirs in value and ours not in value:
                value[ours] = value.pop(theirs)
        long = in_ticks(time) if isinstance(time, str) else time
        time = {} if time is None else {"cook_ticks": round(long * times) if isinstance(long, (int, float)) else time}
        value["cooking"] = {"ingredient": own, "stations": [station], **time, **({"experience": value.pop("experience")} if "experience" in value else {})}
    return value


TITLED = {"CustomItem", "CustomBlock", "CustomMob", "CustomEnchantment"}


# Whom a mob follows or defends goes by their UUID, and whoever has them has that.
BY_UUID = {"FollowTask": "whom", "Fighter": "defends"}


# Types that take more than their own fields.
also_takes = {
    "BlockPos": as_place("BlockPos", 3),
    "Location": as_place("Location", 3),
    "Vec3": as_place("Vec3", 3),
    "ChunkPos": as_place("ChunkPos", 2),
    # (`set_flight(player, True)`)
    "Flight": lambda value: raw.Flight(value, False, 1) if isinstance(value, bool) else None,
    "OpenSlot": lambda value: raw.OpenSlot(value, raw.SlotUse.PUT_AND_TAKE, [], 0) if type(value) is int else None,
    # (An `Area` of the SDK.)
    "BlockArea": lambda value: value._whole() if hasattr(value, "_whole") else None,
}


# The items and blocks the plugin brings: their whole ids by their names. (_run.py puts them there.)
things = {}
# (And its skins.)
skins = set()


def in_full(item):
    """An item with its whole id, as the server tells of it: `minecraft:bread`."""
    if ":" not in item.id:
        item = copy(item)
        item.id = things.get(item.id, f"minecraft:{item.id}")
    return item


def with_more(item, more):
    """An item with what else is said of it beside it: `give_item(player, stack, lore="Mine")`."""
    if isinstance(item, str):
        return {"id": item, **more}
    if isinstance(item, raw.ItemStack):
        item = {key: value for key, value in vars(item).items() if value is not None and value != []}
    return {**item, **more} if isinstance(item, Mapping) else item


def with_slots(menu: dict) -> dict:
    """A menu whose items say no slot has them in a row, and it has as many rows as it needs."""

    def placed(i, one):
        if isinstance(one, Mapping) and "item" not in one:
            return {"slot": one.get("slot", i), "item": {key: own for key, own in one.items() if key != "slot"}}
        if isinstance(one, Mapping):
            # (`{"slot": 4, "item": "bread", "count": 3}`: what more there is to say of the item can stand beside it.)
            more = {key: own for key, own in one.items() if key not in ("slot", "item")}
            return {"slot": one.get("slot", i), "item": with_more(one["item"], more) if more else one["item"]}
        return {"slot": i, "item": one} if isinstance(one, (str, raw.ItemStack)) else one

    items = menu.get("items")
    if isinstance(items, (list, tuple)):
        items = [placed(i, one) for i, one in enumerate(items) if one is not None]
        menu = {**menu, "items": items}
    elif isinstance(items, Mapping) and "item" not in items:
        # (`{4: {"item": "bread", "name": "Lunch"}}`)
        items = {slot: placed(slot, one)["item"] if isinstance(one, Mapping) and "id" not in one and "item" in one else one for slot, one in items.items()}
        menu = {**menu, "items": items}
    if "rows" in menu and menu.get("open") is not True:
        return menu
    slots = list(items) if isinstance(items, Mapping) and "item" not in items else [items] if isinstance(items, Mapping) else items or ()
    open = menu.get("open", ()) if menu.get("open") is not True else ()
    slots = [one.get("slot") if isinstance(one, Mapping) else getattr(one, "slot", one[0] if isinstance(one, tuple) and one else one) for one in [*slots, *(open if isinstance(open, (list, tuple)) else [open])]]
    rows = menu.get("rows", max((slot for slot in slots if type(slot) is int), default=0) // 9 + 1)
    # (`open=True`: all that hold none of its items.)
    all = {"open": [slot for slot in range(rows * 9 if rows in range(1, 7) else 0) if slot not in slots]} if menu.get("open") is True else {}
    return {**menu, "rows": rows, **all}


#: What a record is made into that says things another way.
in_shape = {
    "CustomItem": as_item,
    "CustomBlock": as_block,
    "CustomMob": lambda value: placed("CustomMob", value),
    "CustomRecipe": as_recipe,
    "BlockDrop": amounts("min", "max"),
    "LootEntry": in_entry,
    "LootPool": as_pool,
    "CameraShot": as_shot,
    "Border": as_border,
}


def not_there(name: str, key, value, where, names) -> TypeError:
    """What to say of a `key` that means nothing."""
    if name == "Npc" and callable(value):
        return TypeError(f"{where} has a function {key!r}, and nobody calls it there: @on.interact_entity before a function (player, entity, hand) hears of clicks, and @npc(at=..., name=...) before one (player) makes somebody who always stands there")
    if name == "Button":
        if callable(value):
            return TypeError(f"{where} has a function {key!r}, and nobody calls it there: `await player.ask(title=..., buttons=[...])` calls a button's on_click, and gives the number of the button")
        meant = "picture" if str(key).lower().startswith(("image", "icon", "img", "texture", "item")) else "text"
        return TypeError(f"{where} has {key!r}, which means nothing there: did you mean {meant}? It can have {', '.join(names)}")
    if name in ABOUT and callable(value):
        (kind, usual), word = ABOUT[name], str(key).removeprefix("on_")
        # (`on_break` of a block is `on.block_break`.)
        those = [event for event, by in tables.about.items() if kind in by]
        meant = (word, f"{kind}_{word}", f"{word}_{kind}", *tables.others.get(word, ()), *(event for event in those if word in event.split("_")), usual)
        event = next(event for event in meant if event in those)
        return TypeError(f"{where} has a function {key!r}, and nobody calls it there: @on.{event}({kind}={where.rpartition('.')[2].rpartition(']')[2] or '...'!r}) before a function, beside `content`, hears of it")
    return TypeError(f"{where} has {key!r}, which means nothing there: {meant_by(name, str(key), names)}")


#: By what the events of a plugin's own things are chosen, and one of these events.
ABOUT = {"CustomItem": ("item", "interact"), "CustomBlock": ("block", "interact"), "CustomMob": ("mob", "interact_entity")}


def record(name: str, fields):
    cls = getattr(raw, name)
    parts = [(field, converter(type)) for field, type, *_ in fields]
    if name == "BlockPos":
        parts = [(field, (lambda value, where, to=to: to(in_block(value), where)) if field in "xyz" else to) for field, to in parts]
    if name in BY_UUID:
        parts = [(field, (lambda value, where, to=to: to(getattr(value, "uuid", value), where)) if field == BY_UUID[name] else to) for field, to in parts]
    names = [field for field, *_ in fields]
    other = also_takes.get(name, lambda value: None)
    # What needs nothing but a name or a text can be just that: `"diamond"` is one diamond, `"sharpness"` its level I.
    must = [field for field in fields if len(field) == 2]
    if len(must) == 1 and must[0][1] == "string":
        # (`{"follow": player}` is `{"follow": {"whom": player.uuid}}`.)
        other = lambda value: cls(**{must[0][0]: value}) if isinstance(value, str) or (name in BY_UUID and hasattr(value, "uuid")) else None
    short = tables.speaks.get(name)
    ways = {spelled(case) for case, _, type in tables.types[dict((field, type) for field, type, *_ in fields)[short]][1] if type is not None} if short else ()

    def convert(value, where):
        wrongs = None if where is None else Wrongs()
        if name == "ButtonForm" and isinstance(value, (dict, cls)):
            value = with_pictures(value, where)
        if type(value) is not cls:
            given = value
            if isinstance(value, dict):
                if name in TITLED and isinstance(value.get("id"), str):
                    # `{"id": "ruby", "name": "Ruby"}`: the name is what players see then.
                    title = {"display_name": value["name"]} if "name" in value else {}
                    value = {**title, **{key: own for key, own in value.items() if key != "id"}, "name": value["id"]}
                for own, same in (("color", "colour"), ("colour", "color")):
                    # (They are the same, whichever it is here.)
                    if own in names and own not in value and same in value:
                        value = {own if key == same else key: one for key, one in value.items()}
                if name == "ItemStack":
                    value = as_item_stack(value, names)
                if name in in_shape:
                    value = in_shape[name](value)
                if short and short not in value:
                    # `{"food": ...}` of an item is its `behaviour`.
                    said, *more = [key for key in value if key not in names and spelled(str(key)) in ways] or [None]
                    if more:
                        if where is None:
                            raise Again
                        raise TypeError(f"{where} has {said!r} and {more[0]!r}: only one of them can be its {short}")
                    if said:
                        value = {short: {said: value[said]}, **{key: own for key, own in value.items() if key != said}}
                if odd := [key for key in value if key not in names]:
                    if where is None:
                        raise Again
                    wrongs.all += [not_there(name, key, value[key], where, names) for key in odd]
                    value = {key: own for key, own in value.items() if key in names}
                if name == "ItemMenu":
                    value = with_slots(value)
                if name in TITLED and isinstance(value.get("name"), str):
                    # (`ruby_ore` is a Ruby Ore.)
                    value = {"display_name": value["name"].replace("_", " ").title(), **value}
                try:
                    value = cls(**value)
                except TypeError as error:
                    if where is None:
                        raise Again from None
                    missing = error
                else:
                    missing = None
                if missing:
                    # (Who wrote `ticks` for `duration` is told of that, and not that `duration` is missing.)
                    wrongs.tell()
                    raise TypeError(f"{where}: {missing}")
            elif name == "Vec3" and type(value) in (int, float) and where is not None and re.search(r"\bspread$", where):
                # (`spread=1` is as wide each way.)
                value = cls(value, value, value)
            else:
                value = other(value)
            if value is None:
                # (`server.explode(server.highest_block(at), 4)`)
                is_height = name in ("BlockPos", "Location") and type(given) in (int, float)
                wrong(where, f"a place: that would be (at.x, {given}, at.z, at.dimension)" if is_height else f"{'an' if name[0] in 'AEIOU' else 'a'} {name}", given)
        out = value
        for field, to in parts:
            now = getattr(value, field)
            if where is None:
                new = to(now, None)
            else:
                new = now
                with wrongs:
                    new = to(now, f"{where}.{field}")
            if new is not now:
                if out is value:
                    out = copy(value)
                setattr(out, field, new)
        if where is not None:
            wrongs.tell()
        return out

    return convert


# A dimension can be given by its id, with `minecraft:` left out or not.
VANILLA = {"minecraft:overworld": "OVERWORLD", "minecraft:the_nether": "NETHER", "minecraft:the_end": "THE_END"}


def dimensions():
    from . import server  # (It needs all of this first.)

    return server.dimensions() if server._state["running"] else ()


def dimension_named(name: str):
    id = name if ":" in name else f"minecraft:{name}"
    if id in VANILLA:
        return convert("Dimension", VANILLA[id], "dimension")
    there = {one.id: one.dimension for one in dimensions()}
    # `"arena"` is `mygame:arena`, if no other is called so.
    own = [of for one, of in there.items() if one.endswith(f":{name}")]
    return there.get(id) or (own[0] if len(own) == 1 else None)


def dimension_id(of) -> str:
    """The id of a dimension: `minecraft:the_nether`, `mypack:moon`. This is what to write down and to compare."""
    of = convert("Dimension", of, "dimension_id: dimension")
    own = (id for id, case in VANILLA.items() if of == convert("Dimension", case, "dimension"))
    return next(own, None) or next((one.id for one in dimensions() if one.dimension == of), "minecraft:overworld")


by_id = {"Dimension": dimension_named}


def drops_named(value):
    """What a block drops as it is: `drops="ruby"`, `drops=["ruby", BlockDrop("stick", chance=0.5)]`."""
    if isinstance(value, str):
        return raw.BlockDrops_Items(value)
    return raw.BlockDrops_Several(value) if isinstance(value, (list, tuple)) else None


# (`leaves="bowl"`)
def ground_named(value):
    """`ground="flat"` is a superflat world, `ground="overworld"` land like there."""
    if not isinstance(value, str):
        return None
    if value == "flat":
        return raw.WorldGround_Flat([raw.FlatLayer(block, height) for block, height in (("bedrock", 1), ("dirt", 2), ("grass_block", 1))])
    return raw.WorldGround_Empty() if value in ("void", "nothing") else raw.WorldGround_Like("overworld" if value == "normal" else value)


def skin_named(value):
    """`skin="Steve"` is a player's, unless the plugin has one of that name."""
    if not isinstance(value, str):
        return None
    return raw.NpcSkin_Custom(value) if ":" in value or value in skins else raw.NpcSkin_Player(value)


def viewers_named(value):
    """`seen_by="staff.vanish"`: who has that right. `seen_by=[friend, another]`: they alone."""
    if isinstance(value, str):
        return raw.Viewers_WithPermission(value)
    return raw.Viewers_Only(persons(value, None)) if isinstance(value, (list, tuple, set)) else None


as_named = {"Viewers": viewers_named, "NpcSkin": skin_named, "WorldGround": ground_named, "BlockDrops": drops_named, "ButtonPicture": lambda value: raw.ButtonPicture_Item(value) if isinstance(value, str) else None, "Leftover": lambda value: raw.Leftover_Item(value) if isinstance(value, str) else None}


#: What others call the rows of a form.
ROWS = {
    **dict.fromkeys(("INPUT", "TEXT_INPUT", "TEXT_FIELD", "STRING"), "TEXT"),
    **dict.fromkeys(("CHECKBOX", "SWITCH", "BOOLEAN"), "TOGGLE"),
    **dict.fromkeys(("SELECT", "CHOICE"), "DROPDOWN"),
    **dict.fromkeys(("NUMBER", "RANGE"), "SLIDER"),
    **dict.fromkeys(("PARAGRAPH", "HEADER"), "LABEL"),
}


def variant(name: str, cases):
    of_case = {case: getattr(raw, f"{name}_{of}", None) or getattr(raw, f"{name}_{of}_") for case, of, _ in cases}
    with_something = {of_case[case]: converter(type) for case, _, type in cases if type is not None}
    plain = {case: of_case[case]() for case, _, type in cases if type is None}
    empty = {type(value) for value in plain.values()}
    # `FoodSpec(...)` alone says that it is `ItemBehaviour.Food`.
    held = [type for _, _, type in cases if type in tables.types and tables.types[type][0] == "record"]
    speaks_for = {getattr(raw, type): of_case[case] for case, _, type in cases if held.count(type) == 1}
    fields = {getattr(raw, type): {field for field, *_ in tables.types[type][1]} for type in held}
    ways = [f"{name}.{case}{'' if type is None else '(...)'}" for case, _, type in cases]
    with_fields = {of_case[case] for case, _, type in cases if type in held}
    # (`{"run_command": "/yes"}` is `Click.RunCommand("/yes")`.)
    in_one = lambda word: spelled(word).replace("_", "")
    by_case = {in_one(case): of_case[case] for case, _, type in cases if type is not None}
    named = by_id.get(name, lambda value: None)
    wanted = f"one of {some(ways)}{' or the id of a dimension there is' if name in by_id else ''}"

    def convert(value, where):
        kind = type(value)
        if kind in empty:
            return value
        if to := with_something.get(kind):
            new = to(value.value, None if where is None else f"{where}.value")
            return value if new is value.value else kind(new)
        if of := speaks_for.get(kind):
            return convert(of(value), where)
        if isinstance(value, Mapping) and value:
            # `{"type": "dropdown", "label": "Why?", "options": ["Spam"]}`: which of them it is stands beside what it has.
            if isinstance(said := value.get("type"), str) and (of := by_case.get(in_one(ROWS.get(spelled(said), said) if name == "FormField" else said))):
                rest = {key: one for key, one in value.items() if key != "type"}
                if name == "FormField" and of in with_fields and "default" in rest:
                    # (`"default": "Spam"` is one of the `options`.)
                    initial, options = rest.pop("default"), rest.get("options") or []
                    rest = {"initial": options.index(initial) if initial in options else initial, **rest}
                return convert(of(next(iter(rest.values())) if len(rest) == 1 and of not in with_fields else rest), where)
            # `{"food": ...}` is `ItemBehaviour.Food(...)`.
            if len(value) == 1 and (of := by_case.get(in_one(str(next(iter(value)))))):
                return convert(of(next(iter(value.values()))), where)
            # `{"title": ..., "buttons": [...]}` can only be a form with buttons.
            fits = [cls for cls in speaks_for if fields[cls].issuperset(value)]
            if len(fits) != 1:
                # (What is most like `{"title": ..., "content": ..., "buttons": ...}` is told what is wrong with it.)
                shared = sorted(((len(fields[cls].intersection(value)), i) for i, cls in enumerate(speaks_for)), reverse=True)
                if shared and shared[0][0] > (shared[1][0] if len(shared) > 1 else 0):
                    fits = [list(speaks_for)[shared[0][1]]]
            if len(fits) == 1:
                return convert(speaks_for[fits[0]](value), where)
        if isinstance(value, str) and (found := plain.get(spelled(value)) or named(value)) is not None:
            return found
        if name in as_named and (new := as_named[name](value)) is not None:
            return convert(new, where)
        if isinstance(value, Mapping) and isinstance(value.get("type"), str):
            return wrong(inside(where, "type"), wanted, value["type"])
        return wrong(where, wanted, value)

    return convert


#: What the slots of armour and the hands are called elsewhere.
WORN = {"hand": "MAIN_HAND", "mainhand": "MAIN_HAND", "offhand": "OFF_HAND", "helmet": "HEAD", "chestplate": "CHEST", "leggings": "LEGS", "boots": "FEET"}
PIECES = {"head": "HELMET", "chest": "CHESTPLATE", "legs": "LEGGINGS", "feet": "BOOTS"}


def enum(name: str, cases):
    cls = getattr(raw, name)
    known = {case: getattr(cls, case) for case in cases}

    def convert(value, where):
        if type(value) is cls:
            return value
        # (`notched_10` is `NOTCHED10`.)
        if isinstance(value, str) and (found := known.get(spelled(value)) or known.get(WORN.get(value.lower())) or known.get(PIECES.get(value.lower())) or known.get(spelled(value).replace("_", ""))) is not None:
            return found
        # (`turn=90`: so many degrees clockwise.)
        if name == "TemplateTurn" and re.fullmatch(r"-?\d+", str(value)) and int(value) % 90 == 0:
            return (cls.NONE, cls.RIGHT, cls.AROUND, cls.LEFT)[int(value) // 90 % 4]
        return wrong(where, f"one of {some(f'{name}.{case}' for case in cases)}", value)

    return convert


def flags(name: str, cases):
    cls = getattr(raw, name)
    one_of = enum(name, cases)

    def convert(value, where):
        if type(value) is cls:
            return value
        if value is None or isinstance(value, bytes):
            wrong(where, f"some of {some(f'{name}.{case}' for case in cases)}", value)
        out = cls(0)
        # (One alone is itself.)
        for one in (value,) if isinstance(value, str) else value:
            out |= one_of(one, where)
        return out

    return convert


kinds = {"record": record, "variant": variant, "enum": enum, "flags": flags}
made = {}


def converter(type_):
    """What makes a value into one of this type of the tables: `(value, where) -> value`."""
    if type(type_) is tuple:
        return several[type_[0]](*type_[1:])
    if type_ in simple:
        return simple[type_]
    if type_ not in made:
        # (Types can hold themselves.)
        made[type_] = lambda value, where: made[type_](value, where)
        kind, of = tables.types[type_]
        made[type_] = kinds[kind](type_, of)
    return made[type_]


def convert(type_, value, where: str):
    """A value as the server takes it. `where` is what the plugin would call it."""
    to = converter(type_)
    try:
        return to(value, None)
    except Again:
        pass
    return to(value, where)


def holder(value, where):
    """Whoever has a score or is on a team: a player by their name, other entities by their UUID, or any word."""
    if isinstance(value, raw.Player):
        return value.name
    return converter("string")(value.uuid if isinstance(value, raw.Entity) else value, where)


def person(value, where):
    """Somebody by their name or UUID, or the player themselves."""
    return value.uuid if isinstance(value, raw.Player) else converter("string")(getattr(value, "uuid", value), where)


def persons(value, where):
    """Those who may see something, by their UUIDs or as players: several of them, or one alone. (None: everybody.)"""
    if value is None:
        return None
    return [person(one, where and f"{where}[{i}]") for i, one in enumerate(value if isinstance(value, (list, tuple, set)) else [value])]


def listeners(value, where):
    """Who alone hears or sees something: one, or several. (None: everybody.)"""
    if value is None:
        return None
    to = converter("s32")
    return [to(one, where and f"{where}[{i}]") for i, one in enumerate(value)] if isinstance(value, (list, tuple, set)) else [to(value, where)]


def converter_of(name: str, param: str, type):
    """What makes a value of a call into what it takes."""
    if param == "only":
        return listeners
    if param in ("of", "players") and type in (("list", "string"), ("option", ("list", "string"))):
        return persons
    return holder if param == "holder" else person if param in ("who", "uuid") and type == "string" and name != "ask" else converter(type)


def _turned(params, values) -> list:
    """`drop_item(location, "bread")`, `set_block("stone", pos)`: elsewhere they stand the other way round."""
    values, place, thing = list(values), ("BlockPos", "Location", "Vec3"), ("string", "ItemStack")
    says = lambda value: isinstance(value, (str, raw.ItemStack)) or (isinstance(value, Mapping) and isinstance(value.get("id"), str) and "x" not in value)
    for i in range(len(params) - 1):
        one, other = (type[1] if isinstance(type, tuple) and type[0] == "option" else type for _, type, *_ in params[i : i + 2])
        if one in place and other in thing or one in thing and other in place:
            wrong, right = (i, i + 1) if one in place else (i + 1, i)
            if says(values[wrong]) and not isinstance(values[right], (int, type(None))) and not says(values[right]):
                values[i : i + 2] = values[i + 1], values[i]
            break
    # (`join_team("red", player)`, `send_message("Hi", player)`)
    for i, (param, *_) in enumerate(params[:-1]):
        if param in (*people, *entities, "holder"):
            if says(values[i]) and isinstance(values[i + 1], (raw.Player, raw.Entity)) and params[i + 1][0] not in (*people, *entities):
                values[i : i + 2] = values[i + 1], values[i]
            break
    return values


def convert_all(name: str, params, values) -> tuple:
    """All values of a call, one of which cannot be meant."""
    out, values = [], _turned(params, values)
    for (param, type_, *_), value in zip(params, values):
        try:
            to = converter_of(name, param, type_)
            out.append(convert(type_, value, f"{name}: {param}") if to not in (holder, person, persons, listeners) else to(value, f"{name}: {param}"))
        except TypeError as error:
            # Which value belongs where, if it was one of the call's own.
            if len(params) > 1 and str(error).startswith((f"{name}: {param} is ", *([f"{name}: {param} "] if "nothing there: it can" in str(error) else []))):
                error.args = (f"{error} ({name} takes {', '.join(one[0] for one in params)})",)
            if name == "open_inventory" and isinstance(value, dict) and "items" in value:
                error.args = (f"{error}: `open_menu(player, title=..., rows=..., items=...)` shows a chest of the plugin's own",)
            if name == "schedule" and callable(value):
                error.args = (f"{error}: `after(20, run)` and `every(20, run)` run a function",)
            raise
    return tuple(out)
