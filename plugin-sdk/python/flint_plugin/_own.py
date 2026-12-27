"""What an item, a block or a mob of a plugin hears of itself: `items={"wand": {"texture": ..., "on_use": use}}`. It is
an event of the plugin that is only told of that one, as with `@on.interact(item="wand")`."""

import asyncio
from collections.abc import Mapping

from . import _convert, on, server
from ._loop import failed, loop
from ._shapes import Wrongs, word_of

#: By what an event is chosen for each sort of things, and what events are called there besides their own names.
_SORTS = {
    "items": ("item", "an item", {"on_use": "interact", "on_hit": "blow", "on_eat": "consume", "on_drink": "consume", "on_drop": "drop_item", "on_pickup": "pickup_item", "on_release": "item_release", "on_break": "item_break"}),
    "blocks": ("block", "a block", {"on_use": "interact", "on_hit": "block_hit", "on_break": "block_break", "on_place": "block_place"}),
    "mobs": ("mob", "a mob", {"on_use": "interact_entity", "on_interact": "interact_entity", "on_spawn": "entity_spawn", "on_damage": "entity_damage", "on_death": "entity_death"}),
}
# What else they are called.
_OTHERS = {
    **dict.fromkeys(("onclick", "onrightclick"), "on_use"), **dict.fromkeys(("onleftclick", "onattack"), "on_hit"), "onconsume": "on_eat", "onhurt": "on_damage",
    **dict.fromkeys(("onbroken", "ondestroy", "onmined", "onmine"), "on_break"), **dict.fromkeys(("onkill", "ondie", "onkilled"), "on_death"),
    "onshoot": "on_release", "onplaced": "on_place", "onequip": "on_wear",
}


def without(sort: str, things):
    """What there is of a plugin's `items`, `blocks` or `mobs` without their functions, which hear of them from now on."""
    if sort not in _SORTS or not isinstance(things, (Mapping, list, tuple)):
        return things
    wrongs = Wrongs()
    if isinstance(things, Mapping):
        out = {name: _hears(sort, name, one, wrongs) for name, one in things.items()}
        # (One alone.)
        name = things.get("id", things.get("name"))
        out = _hears(sort, name, things, wrongs) if isinstance(name, str) else out
    else:
        out = [_hears(sort, one.get("id", one.get("name")), one, wrongs) if isinstance(one, Mapping) else one for one in things]
    wrongs.tell()
    return out


def _hears(sort: str, name, thing, wrongs):
    if not isinstance(thing, Mapping) or not isinstance(name, str):
        return thing
    what, a_thing, short = _SORTS[sort]
    own = {key: run for key, run in thing.items() if str(key).startswith("on_") and callable(run)}
    for key, run in own.items():
        event = short.get(key, key.removeprefix("on_"))
        if what in _convert.tables.about.get(event, ()):
            getattr(on, event)(**{what: name})(run)
            if event == "entity_spawn":
                _begins(on._handlers[event][-1], f"{key} of {name}")
            continue
        with wrongs:
            like = _OTHERS.get(word_of(key))
            meant = f"did you mean {like}? It" if like in short else a_thing
            raise TypeError(f"content.{sort}: there is no {key} of {name}: {meant} can have {', '.join(short)} and the events that name one")
    return {key: one for key, one in thing.items() if key not in own} if own else thing


def _begins(run, what: str):
    """A plugin is not asked about what it does itself, but its own mobs hear when they begin, whoever spawns them."""
    if not (spawn := getattr(server, "spawn_entity", None)):
        return  # (No file of the plugin's names it.)

    def spawn_entity(*given, **named):
        id = spawn(*given, **named)
        if entity := server.get_entity(id):
            try:
                if asyncio.iscoroutine(said := run(entity)):
                    loop.create_task(said, name=what)
            except Exception as error:
                failed(what, error)
        return id

    server.spawn_entity = spawn_entity
