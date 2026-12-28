"""What a place in the world is asked: `player.location.distance(spawn)`, `pos.offset(0, 1, 0)`. (types.py gives it to them.
Who reads a plugin's code before there is a server wants the names of this, too: flint_plugin_build/build.py.)"""

import math
from collections.abc import Mapping

SIDES = {"up": (0, 1, 0), "down": (0, -1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
# What others call them.
OTHERWISE = {
    **{one: "offset(0, 1, 0)" for one in ("add", "plus", "translate", "relative", "subtract")},
    **{one: 'next("up")' for one in ("above", "up")},
    **{one: 'next("down")' for one in ("below", "down")},
    **{one: f'next("{one}")' for one in ("north", "south", "east", "west")},
    **{one: "distance(there)" for one in ("distanceto", "distancesquared", "dist")},
    **{one: "block()" for one in ("getblock", "toblock", "toblocklocation", "blockpos", "floor")},
    **{"getdirection": "direction()", "lookat": "facing(to)", "tocenterlocation": "center()", "middle": "center()"},
}


def _numbers(at):
    """The x, y and z of a place, however it is said, and its dimension, if it says one."""
    if not hasattr(at, "x"):
        at = getattr(at, "location", at)
    if isinstance(at, Mapping):
        three, dimension = [at.get(name) for name in "xyz"], at.get("dimension")
    elif isinstance(at, (tuple, list)):
        three, dimension = list(at[:3]), at[3] if len(at) == 4 else None
    else:
        three, dimension = [getattr(at, name, None) for name in "xyz"], getattr(at, "dimension", None)
    return (three, dimension) if len(three) == 3 and all(isinstance(one, (int, float)) for one in three) else (None, None)


def _place(at, call):
    three, dimension = _numbers(at)
    if three is None:
        raise TypeError(f"{call}: it takes a place, such as `player.location` or `(1, 64, 3)`, and not {at!r}")
    return three, dimension


class _Both:
    def distance(self, to) -> float:
        (x, y, z), dimension = _place(to, "distance")
        if dimension is not None and self.dimension != dimension:
            return math.inf
        return math.hypot(self.x - x, self.y - y, self.z - z)

    def offset(self, x=0, y=0, z=0):
        if not isinstance(x, (int, float)):
            x, y, z = _place(x, "offset")[0]
        return self._moved(self.x + x, self.y + y, self.z + z)


def give(Location, BlockPos, Vec3) -> None:
    class OfLocation(_Both):
        def _moved(self, x, y, z, yaw=None, pitch=None):
            return Location(x, y, z, yaw=self.yaw if yaw is None else yaw, pitch=self.pitch if pitch is None else pitch, dimension=self.dimension)

        def direction(self):
            yaw, pitch = math.radians(self.yaw), math.radians(self.pitch)
            return Vec3(-math.sin(yaw) * math.cos(pitch), -math.sin(pitch), math.cos(yaw) * math.cos(pitch))

        def facing(self, to):
            (x, y, z), _ = _place(to, "facing")
            dx, dy, dz = x - self.x, y - self.y, z - self.z
            return self._moved(self.x, self.y, self.z, math.degrees(math.atan2(-dx, dz)), math.degrees(math.atan2(-dy, math.hypot(dx, dz))))

        def block(self):
            return BlockPos(math.floor(self.x), math.floor(self.y), math.floor(self.z), dimension=self.dimension)

    class OfBlockPos(_Both):
        def _moved(self, x, y, z):
            return BlockPos(math.floor(x), math.floor(y), math.floor(z), dimension=self.dimension)

        def next(self, side, blocks=1):
            by = SIDES.get(str(side).lower())
            if by is None:
                raise ValueError(f"next: {side!r} is none of {', '.join(SIDES)}")
            return self._moved(self.x + by[0] * blocks, self.y + by[1] * blocks, self.z + by[2] * blocks)

        def center(self):
            return Location(self.x + 0.5, self.y + 0.5, self.z + 0.5, dimension=self.dimension)

    for of, calls in ((Location, OfLocation), (BlockPos, OfBlockPos)):
        for name, call in {**vars(_Both), **vars(calls)}.items():
            if not name.startswith("__"):
                call.__qualname__ = f"{of.__name__}.{name}"
                setattr(of, name, call)
