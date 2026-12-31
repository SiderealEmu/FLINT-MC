"""A player is one thing, however often the server tells of them: `player == first`, `player in playing` and what is
written on them, `player.kills = 3`, are as anybody expects. Who is kept for later tells how they are then."""

from weakref import ref

from ._meant import only_said

#: What never changes about them, but for the id of a player who left and came back.
_LASTING = ("id", "uuid", "edition")
#: How many who are gone are remembered because the plugin wrote something on them: a mob's land may only be asleep.
_GONE = 10_000

everybody: "dict[str, Everybody]" = {}
#: `Player` and `Entity`.
SOMEBODY: tuple[type, ...] = ()


class Everybody:
    """Those of one class. What is said of them lies in their `__dict__`, and in its `_last` once that is old."""

    def __init__(self, cls: type, fields: list[str], stays: bool):
        # (By their uuids: a player who comes back is the same, with another id.)
        self.all: dict[str, ref] = {}
        # Those that are remembered though the plugin may not keep them.
        self.held: dict[str, object] = {}
        # Those that the server told of since Flint called the plugin, by their ids, and the uuids of those before.
        self.told: dict[int, object] = {}
        self.before: list[str] = []
        self.most, self.stays, self.fields = 64, stays, frozenset(fields)
        self.changing = tuple(name for name in fields if name not in _LASTING and (name != "name" or not stays))
        # How they are now, or None. (server.py says how.)
        self.ask = lambda id: None
        self._give(cls, fields)

    def _give(self, cls, fields):
        everyone, held, told, changing, count, begins = self.all, self.held, self.told, self.changing, len(fields), cls.__init__
        # (Written out for these fields, since the server says it often: of all mobs there are, each tick.)
        known = {"make": object.__new__, "begins": begins, "everyone": everyone, "ref": ref, "held": held, "told": told, "self": self}
        exec(
            "\n".join([
                "def __new__(cls, *values, **named):",
                # (What the server says of somebody is all of it, in its order.)
                f"    if len(values) != {count}:",
                "        one = make(cls)",
                "        if values or named: begins(one, *values, **named)",
                "        return one",
                f"    {', '.join(fields)} = values",
                "    there = everyone.get(uuid)",
                "    if there is None or (one := there()) is None:",
                "        one = make(cls)",
                "        one.__dict__['_first'] = id",
                "        everyone[uuid] = ref(one)",
                *(["        held[uuid] = one"] if self.stays else []),
                "        if len(everyone) > self.most: self.tidy()",
                "    else: one.__dict__.pop('_last', None)",
                "    own = one.__dict__",
                *[f"    own[{field!r}] = {field}" for field in fields],
                "    told[id] = one",
                "    return one",
            ]),
            known,
        )
        __new__ = known["__new__"]
        del cls.__init__

        def __getattr__(one, name):
            own = one.__dict__
            if name not in changing or "_last" not in own:
                raise AttributeError(f"{cls.__name__!r} object has no attribute {name!r}", name=name, obj=one)
            found = self.ask(one.id)
            if last := own.pop("_last", None):
                # (Who is gone stays as they were last. A `copy(player)` is not who the server knows.)
                own.update(last if found is None or found is one else {name: getattr(found, name) for name in changing})
                told[one.id] = one
            return own[name]

        def __setattr__(one, name, value):
            # (`player.kills = 3` is the plugin's own.)
            if name in self.fields and (name in one.__dict__ or "_last" in one.__dict__):
                raise AttributeError(only_said(name))
            object.__setattr__(one, name, value)

        def __eq__(self, other):
            if self is other:
                return True
            if isinstance(other, SOMEBODY):
                return other.id == self.id
            return other == self.id if isinstance(other, int) else NotImplemented

        def __hash__(self):
            # (As that of their id: `killer in playing`.)
            return hash(self.__dict__.get("_first", self.id))

        for made in (__new__, __getattr__, __setattr__, __eq__, __hash__):
            made.__qualname__ = f"{cls.__name__}.{made.__name__}"
            setattr(cls, made.__name__, made)

    def age(self, one):
        """From here on they are asked for once somebody wants to know."""
        own = one.__dict__
        if "_last" not in own:
            own["_last"] = {name: own.pop(name) for name in self.changing if name in own}

    def _is_written_on(self, one) -> bool:
        own = one.__dict__
        return len(own) + (len(own["_last"]) - 1 if "_last" in own else 0) > len(self.fields) + 1

    def end(self):
        for one in self.told.values():
            if not self.stays and self._is_written_on(one):
                self.held[one.uuid] = one
            self.before.append(one.uuid)
        self.told.clear()

    def begin(self):
        # (What this event tells of was made before.)
        for uuid in self.before:
            there = self.all.get(uuid)
            one = there and there()
            if one is None:
                self.all.pop(uuid, None)
            elif self.told.get(one.id) is not one:
                self.age(one)
        self.before.clear()

    def tidy(self):
        """Forgets whom nobody needs any more."""
        self.most = 1 << 60
        gone = [uuid for uuid, one in self.held.items() if self.ask(one.id) is None]
        written = [(uuid, self.held[uuid]) for uuid in gone if self._is_written_on(self.held[uuid])][-_GONE:]
        for uuid in gone:
            del self.held[uuid]
        self.held.update(written)
        for uuid in [uuid for uuid, there in self.all.items() if there() is None]:
            del self.all[uuid]
        self.most = max(64, 2 * len(self.all))


def changing(call):
    """A call that changes whom it is about, or anybody if it is about nobody alone (a command): they are asked for again."""

    def made(*given):
        try:
            return call(*given)
        finally:
            for of in everybody.values():
                if type(given[0]) is not int:
                    for one in of.told.values():
                        of.age(one)
                elif (one := of.told.get(given[0])) is not None:
                    of.age(one)

    return made


def begin():
    """Flint calls the plugin: whoever is still kept from the last time is asked for anew."""
    for of in everybody.values():
        if of.before:
            of.begin()


def end():
    """The call is over. (Whom nobody keeps is gone with it.)"""
    for of in everybody.values():
        if of.told:
            of.end()


def turn(run):
    """Flint calls this."""

    def made(self, *args):
        begin()
        try:
            return run(self, *args)
        finally:
            end()

    return made


def give(name: str, cls: type, fields: list[str]):
    global SOMEBODY
    everybody[name] = Everybody(cls, fields, name == "Player")
    SOMEBODY = (*SOMEBODY, cls)
