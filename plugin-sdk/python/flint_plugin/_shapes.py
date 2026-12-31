"""Things of a plugin's own, as most people write them down: all that is to be said of an item beside each other,
`{"texture": ..., "attack_damage": 8, "durability": 900}`, and not each in the part of it where the server looks for it."""

import re
from collections.abc import Mapping

import _flint_tables as tables


class Wrongs:
    """Does things of which more may be wrong than one: `with wrongs: ...`. That is all told at once (`tell`), and
    not each only when the one before is mended."""

    def __init__(self) -> None:
        self.all = []

    def __enter__(self):
        return self

    def __exit__(self, kind, error, _) -> bool:
        if not isinstance(error, TypeError):
            return False
        self.all += getattr(error, "all", [error])
        return True

    def tell(self) -> None:
        if not self.all:
            return
        if len(self.all) == 1:
            raise self.all[0]
        said = []
        for error in self.all:
            line = re.sub(r"(: did you mean .*\?) It can have .*$", r"\1", str(error))
            # (`a has 'b', 'c', which mean nothing there: it can have ...`)
            who, key, rest = found.groups() if (found := re.match(r"(.*? has )('.*'), which means nothing there: (it can have .*)$", line)) else (None, "", "")
            at = next((i for i, one in enumerate(said) if who and one.startswith(who) and one.endswith(rest)), None)
            if at is not None:
                said[at] = re.sub(", which means? nothing there: it can have ", lambda _: f", {key}, which mean nothing there: it can have ", said[at], count=1)
            elif line not in said:
                said.append(line)
        if len(said) > 12:
            said[12:] = [f"(and {len(said) - 12} more)"]
        error = TypeError("\n".join(said))
        error.all = self.all
        raise error


def word_of(key) -> str:
    return str(key).lower().replace("_", "").replace("-", "")


def fields_of(name: str) -> list[str]:
    return [field for field, *_ in tables.types[name][1]]


def is_number(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _alike(sample, value) -> bool:
    """Whether both are the same kind of value: a number for a number, a text for a text or for a list of them."""
    if isinstance(sample, list) and not isinstance(value, (list, tuple)):
        return _alike(sample[0], value)
    if is_number(sample) or is_number(value):
        return is_number(sample) and is_number(value)
    return any(isinstance(sample, kind) and isinstance(value, kind) for kind in (str, bool, Mapping, (list, tuple)))


def _way_to(sample: dict, word: str, value) -> list | None:
    """Where in a sample the value that somebody called `word` belongs: the way there."""
    # (`<picture>` is no sample of one.)
    if any(isinstance(own, str) and own.startswith("<") for own in sample.values()):
        return None
    for key, own in sample.items():
        if _alike(own, value) and (not isinstance(own, Mapping) or word_of(key) == word):
            return [key]
    for key, own in sample.items():
        if isinstance(own, Mapping) and (way := _way_to(own, word, value)):
            return [key, *way]
    return None


def _put(thing, way: list, value):
    """`thing` with `value` there, on the way."""
    if thing is not None and not isinstance(thing, Mapping):
        return None
    key, *more = way
    if not more:
        return {**(thing or {}), key: value}
    deeper = _put((thing or {}).get(key), more, value)
    return None if deeper is None else {**(thing or {}), key: deeper}


def _filled(thing, sample):
    """`thing` with whatever the sample has and it has not."""
    if thing is None:
        return sample
    if not isinstance(thing, Mapping) or not isinstance(sample, Mapping):
        return thing
    return {**thing, **{key: _filled(thing.get(key), own) for key, own in sample.items()}}


def placed(name: str, thing: dict) -> dict:
    """`{"health": 40}` of a mob is `{"attributes": {"max_health": 40}}`: the samples of what is said otherwise know
    where it belongs."""
    own, fields, out = tables.otherwise.get(name, {}), fields_of(name), thing
    for key, value in thing.items():
        sample = None if key in fields or value is None else own.get(word_of(key))
        if not isinstance(sample, Mapping):
            continue
        rest = {one: own for one, own in out.items() if one != key}
        if way := _way_to(sample, word_of(key), value):
            there = _put(rest, way, value)
            out = out if there is None else _filled(there, sample)
        elif isinstance(value, bool) and "'<" not in repr(sample):
            # (`transparent=True` is the sample as it stands.)
            out = _filled(rest, sample) if value else rest
    return out


# What a thing is called says what it is: a `ruby_pickaxe`.
_HATS = dict.fromkeys(("helmet", "hat", "cap", "mask", "crown"), "helmet")
_BY_NAME = {
    "tool": ("kind", {"sword": "sword", "pickaxe": "pickaxe", "axe": "axe", "shovel": "shovel", "spade": "shovel", "hoe": "hoe"}, "tier"),
    "armour": ("piece", {**_HATS, "chestplate": "chestplate", "tunic": "chestplate", "leggings": "leggings", "boots": "boots"}, "look"),
}


def in_parts(name: str, thing: dict) -> dict:
    """What of a thing belongs in one of its parts, as `attack_damage` in the `tool` of an item, goes there."""
    part, of = tables.speaks[name], dict((field, type) for field, type, *_ in tables.types[name][1])
    if thing.get(part) is not None:
        return thing
    cases = {case.lower(): fields_of(type) for case, _, type in tables.types[of[part]][1] if type in tables.types and tables.types[type][0] == "record"}
    loose = [key for key in thing if key not in of and key not in cases and thing[key] is not None]
    has = lambda tag: [key for key in loose if key in cases[tag]]
    word = str(thing.get("id") or thing.get("name") or "").rpartition("_")[2]
    said = [tag for tag in cases if thing.get(tag) is not None]
    called = next((tag for tag, (_, names, _) in _BY_NAME.items() if word in names), None)
    if said:
        if len(said) > 1:
            return thing
        (tag,) = said
    elif called and has(called):
        tag = called
    else:
        # (What has nothing but a `durability` can be anything.)
        (most, _, tag), (next_, *_), *_ = sorted(((len(has(tag)), -i, tag) for i, tag in enumerate(cases)), reverse=True)
        if most <= next_:
            return thing
    must, names, second = _BY_NAME.get(tag, (None, {}, None))
    own = thing.get(tag)
    own = {} if own is None or own is True else own
    if not isinstance(own, Mapping):
        return thing
    inside = {**{key: thing[key] for key in has(tag)}, **own}
    if must:
        # (What only hits hard is a sword.)
        kind = names.get(word) or ("sword" if tag == "tool" and ("attack_damage" in inside or "attack_speed" in inside) else None)
        if kind:
            inside.setdefault(must, kind)
        inside.setdefault(second, "iron")
    return {**{key: one for key, one in thing.items() if key != tag and key not in has(tag)}, tag: inside}


def as_item(item: dict) -> dict:
    """All that is to be said of an item can stand beside each other. (Its `rarity` and `lore` are some of its `traits`.)"""
    item = dict(item)
    if isinstance(item.get("armor"), Mapping) and "armour" not in item:
        item["armour"] = item.pop("armor")
    # `tool="pickaxe"`
    item |= {part: {must: item[part]} for part, must in (("tool", "kind"), ("armour", "piece")) if isinstance(item.get(part), str)}
    # (What wears down is a tool as soon as anything else of it is one.)
    if "durability" not in item and (wears := next((key for key in ("max_durability", "max_damage", "uses") if key in item), None)):
        item["durability"] = item.pop(wears)
    item = in_parts("CustomItem", placed("CustomItem", item))
    if is_number(item.get("durability")) and not any(item.get(part) is not None for part in ("tool", "armour", "held", "shield", "food", "behaviour")):
        item = {**{key: own for key, own in item.items() if key != "durability"}, "held": {"durability": item["durability"], "speed": 1}}
    traits = fields_of("ItemTraits")
    beside = {"description" if key == "lore" else key: own for key, own in item.items() if key == "lore" or key in traits}
    if not beside:
        return item
    given = item.get("traits") or {}
    if not isinstance(given, Mapping):
        given = {field: getattr(given, field) for field in traits}
    return {**{key: own for key, own in item.items() if key != "lore" and key not in traits}, "traits": {**given, **beside}}


_SIDES = ("all", "side", "sides", "top", "bottom", "front", "back", "left", "right", "north", "south", "east", "west", "up", "down", "end")


def as_block(block: dict) -> dict:
    """`textures={"top": ..., "side": ...}` of a block, and `texture={...}`: each side has a name of its own."""
    sides = next((block[key] for key in ("textures", "texture") if isinstance(block.get(key), Mapping)), None)
    if sides and all(side in _SIDES for side in sides):
        of = lambda *names: next((sides[name] for name in names if sides.get(name) is not None), None)
        own = {"top": of("top", "up", "end", "all"), "bottom": of("bottom", "down", "end", "all")}
        own |= {"front": of("front", "north"), "back": of("back", "south"), "left": of("left", "west"), "right": of("right", "east")}
        first = of("sides", "side", "all") or next((one for one in own.values() if one is not None), None)
        given = {key: one for key, one in block.items() if key not in ("textures", "texture")}
        block = {"texture": first, **{key: one for key, one in own.items() if one is not None}, **given}
    return placed("CustomBlock", block)


def amounts(least: str, most: str):
    """`count=2` or `count=(1, 3)` of what drops is its least and its most."""

    def convert(value: dict) -> dict:
        amount = value.get("count", value.get("amount"))
        if amount is None or least in value:
            return value
        low, high = (amount.get("min"), amount.get("max")) if isinstance(amount, Mapping) else (amount[0], amount[-1]) if isinstance(amount, (list, tuple)) and amount else (amount, amount)
        return {**{key: own for key, own in value.items() if key not in ("count", "amount")}, least: low, most: high}

    return convert


in_entry = amounts("min_count", "max_count")


def as_pool(value: dict) -> dict:
    """`{"item": "diamond", "chance": 0.1, "count": (1, 2)}` is all of a pool."""
    if value.get("item") is None:
        return value
    of_entry = ("item", "weight", "min_count", "max_count", "count", "amount")
    entry = in_entry({key: own for key, own in value.items() if key in of_entry})
    return {**{key: own for key, own in value.items() if key not in of_entry}, "entries": [entry]}
