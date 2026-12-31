"""Who and what a plugin has standing around: `npc` and `hologram`. The world keeps none of them. They are there while
the plugin runs and their place is in play, so nobody stands there twice and nothing is left behind."""

import math

from . import _convert, _loop, _time, on, server

__all__ = ["hologram", "npc"]

_all = []


def _place(at, what: str):
    """Where that is. Whole numbers are the middle of that block, as `/summon` has it."""
    place = _convert.convert("Location", at, f"{what}: at")
    place.x, place.z = (value + 0.5 if value == math.floor(value) else value for value in (place.x, place.z))
    return place


async def _no_answer(done):
    await done


class _Standing:
    """One of them. As a decorator it takes what is to be done with it."""

    id = place = None

    def __init__(self, what: str, at, on_spawn):
        if server._state["running"]:
            call = "spawn_npc(at, name=...)" if what == "npc" else 'spawn_entity("text_display", at, text=...)'
            raise RuntimeError(f"`{what}(...)` stands at the top of the file and not in a function: it is there as long as the plugin runs. In a function, `server.{call}` puts one there")
        if at is None or isinstance(at, (str, int, float)):
            raise TypeError(f"{what}: at is {at!r}, not a place: (0, 64, 0) or Location(0.5, 64, 0.5)")
        self.what, self.at, self.on_spawn = what, at, on_spawn
        _all.append(self)

    def told(self, run, by: str, *params):
        """The function as one that takes all of `params`. What comes of it is no answer to anything."""
        if not callable(run):
            raise TypeError(f"{self.what}: {by} takes a function")
        fitted = on._fitted(run, params)
        if fitted is None:
            raise TypeError(f"`{getattr(run, '__name__', run)}` of {self.what} is told ({', '.join(params)}): it can take those of them that it needs")

        def told(*about):
            done = fitted(*about)
            return _no_answer(done) if hasattr(done, "__await__") else None

        return told

    def is_there(self) -> bool:
        return self.id is not None and server.get_entity(self.id) is not None

    def put(self):
        self.place = self.place or _place(self.at, self.what)
        if self.is_there() or not server.is_in_play(self.place):
            return
        self.id = self.spawn()
        server.set_saved(self.id, False)
        if self.on_spawn:
            _loop.call(f"on_spawn of {self.what}", self.on_spawn, server.get_entity(self.id))

    def start(self):
        _loop.call(self.what, self.put)


class _Person(_Standing):
    def __init__(self, at, holds, equipment, on_click, on_hit, on_spawn, of):
        self.of, self.wears, self.on_click, self.on_hit = of, {**(equipment or {}), **({} if holds is None else {"hand": holds})}, None, None
        _convert.convert("Npc", of, "npc")
        super().__init__(f"npc {of['name']!r}" if of.get("name") else "npc", at, on_spawn and self.told(on_spawn, "on_spawn", "npc"))
        if on_click:
            self(on_click)
        if on_hit:
            self.on_hit = self.told(on_hit, "on_hit", "player", "npc")

    def __call__(self, run):
        self.on_click = self.told(run, "on_click", "player", "npc")
        return run

    def spawn(self):
        id = server.spawn_npc(self.place, self.of)
        if self.wears:
            server.set_equipment(id, self.wears)
        return id


class _Hologram(_Standing):
    def __init__(self, at, text, every, on_spawn, of):
        self.text, self.often, self.of, self.shown = text, every, of, None
        super().__init__("hologram", at, on_spawn and self.told(on_spawn, "on_spawn", "text"))

    def __call__(self, run):
        if not callable(run):
            raise TypeError("`@hologram(at=...)` goes before a function that returns the text")
        self.text = run
        return run

    def read(self) -> str:
        text = self.text() if callable(self.text) else self.text
        return "\n".join(map(str, text)) if isinstance(text, (list, tuple)) else str(text)

    def spawn(self):
        self.shown = self.read()
        return server.spawn_entity("text_display", self.place, {"billboard": "center", **self.of, "text": self.shown})

    def again(self):
        if self.is_there() and (now := self.read()) != self.shown:
            self.shown = now
            server.merge_entity_data(self.id, {"text": now})

    def start(self):
        super().start()
        if callable(self.text):
            _time.every("5s" if self.often is None else self.often, self.again)


def npc(at, name=None, *, holds=None, equipment=None, on_click=None, on_hit=None, on_spawn=None, **of):
    """A person who is no player, and stands there as long as the plugin runs. The function below is called when somebody
    clicks them: `@npc(at=(10, 64, 3), name="Otto", skin="Notch", watches=8)` before `def keeper(player): ...`."""
    for key in [key for key in of if key.startswith("on_")]:
        if key in ("on_use", "on_interact"):
            on_click = of.pop(key)
        elif key == "on_attack":
            on_hit = of.pop(key)
        else:
            raise TypeError(f"npc: nobody calls {key!r}: it can have on_click, on_hit, on_spawn")
    return _Person(at, holds, equipment, on_click, on_hit, on_spawn, of if name is None else {"name": name, **of})


def hologram(at, text=None, *, every=None, on_spawn=None, **of):
    """A text that floats there as long as the plugin runs: `hologram(at=(0, 66, 0), text=["§6Welcome", "to my server"])`.
    `@hologram(at=(0, 66, 0), every="10s")` before a function asks that for the text again and again."""
    return _Hologram(at, text, every, on_spawn, of)


def _clicked(player, entity, hand):
    for one in _all:
        if one.id == entity.id and hand.name == "MAIN_HAND" and getattr(one, "on_click", None):
            return one.on_click(player, entity)
    return None


def _hit(player, blow):
    for one in _all:
        if blow.target is not None and one.id == blow.target.id and getattr(one, "on_hit", None):
            return one.on_hit(player, blow.target)
    return None


def listen():
    """For when the plugin is built: only what somebody waits for is told."""
    for one in _all:
        if isinstance(one, _Hologram) and one.text is None:
            raise TypeError("a `hologram` has no `text`: a text, a list of lines, or a function below that returns one")
    if any(getattr(one, "on_click", None) for one in _all):
        on.interact_entity(_clicked)
    if any(getattr(one, "on_hit", None) for one in _all):
        on.blow(_hit)


_next = [0]


def _put_back():
    """Whoever is not there and could be: their place came into play, or somebody did away with them."""
    # (No more than some at a time, however many there are.)
    for _ in range(min(len(_all), 20)):
        one = _all[_next[0] % len(_all)]
        _next[0] += 1
        _loop.call(one.what, one.put)


def start():
    for one in _all:
        one.start()
    if _all:
        _time.every(20, _put_back)
