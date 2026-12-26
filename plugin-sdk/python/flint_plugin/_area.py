"""Boxes of blocks that are read and put down all at once. The same as in the Rust SDK (src/area.rs)."""

from . import server
from .types import BlockArea


def _bare(name: str) -> str:
    return name.partition("[")[0]


def _full(name: str) -> str:
    """`stone` and `minecraft:stone` are the same."""
    return name if not name or ":" in name else f"minecraft:{name}"


class Area:
    """Blocks to read from the world, to change and to put (back) into it, thousands at a time.

    Places are counted from its own corner with the smallest x, y and z. An empty name is no block at
    all: what the world has there stays. A million blocks (1,048,576) go at a time.
    """

    def __init__(self, width: int, height: int, depth: int):
        """An area in which no block is said yet."""
        self.width, self.height, self.depth = width, height, depth
        self.palette: list[str] = [""]
        #: The place in `palette` of every block, by `x + z * width + y * width * depth`.
        self.blocks: list[int] = [0] * (width * height * depth)
        self._data: dict[int, str] = {}

    @classmethod
    def read(cls, start, end) -> "Area":
        """All the blocks from one corner to the other, with what is in the chests there."""
        return cls.of(server.read_blocks(start, end))

    @classmethod
    def of(cls, found) -> "Area":
        """The blocks of a building (`server.read_building(file).area`), to look at and to change."""
        if isinstance(found, Area):
            return found.copy()
        area = cls(0, 0, 0)
        area.width, area.height, area.depth = found.width, found.height, found.depth
        area.palette, area.blocks, area._data = list(found.palette), list(found.blocks), dict(found.data)
        return area

    def copy(self) -> "Area":
        """The same once more, to change it and keep the first."""
        area = Area(0, 0, 0)
        area.width, area.height, area.depth = self.width, self.height, self.depth
        area.palette, area.blocks, area._data = self.palette[:], self.blocks[:], dict(self._data)
        return area

    def _at(self, x: int, y: int, z: int) -> int:
        inside = 0 <= x < self.width and 0 <= y < self.height and 0 <= z < self.depth
        return x + (z + y * self.depth) * self.width if inside else -1

    def kind(self, block: str) -> int:
        """The number a block has in it, for `blocks`: a number is put down faster than a name."""
        block = _full(block)
        if block not in self.palette:
            self.palette.append(block)
        return self.palette.index(block)

    def __getitem__(self, place: tuple[int, int, int]) -> str:
        """The block at a place, `area[x, y, z]`; '' where none is said, and outside."""
        at = self._at(*place)
        return "" if at < 0 else self.palette[self.blocks[at]]

    def __setitem__(self, place: tuple[int, int, int], block: str) -> None:
        """Puts a block at a place. '' leaves what the world has there."""
        at = self._at(*place)
        if at >= 0:
            self.blocks[at] = self.kind(block)
            self._data.pop(at, None)

    def fill(self, block: str) -> None:
        """Makes one block of all."""
        kind = self.kind(block)
        self._data = {at: data for at, data in self._data.items() if self.blocks[at] == kind}
        self.blocks = [kind] * len(self.blocks)

    def replace(self, old: str, block: str) -> int:
        """Puts another block in the place of some; `old` with properties means only those that are just so. How many there were."""
        wanted = _full(old)
        olds = {i for i, name in enumerate(self.palette) if (name if "[" in old else _bare(name)) == wanted}
        if not olds:
            return 0
        kind = self.kind(block)
        self._data = {at: data for at, data in self._data.items() if self.blocks[at] not in olds or self.blocks[at] == kind}
        count = sum(map(self.blocks.count, olds))
        # (One table for all is far quicker than a look at each.)
        to = [kind if i in olds else i for i in range(len(self.palette))]
        self.blocks = list(map(to.__getitem__, self.blocks))
        return count

    def count(self) -> list[tuple[str, int]]:
        """How many there are of each block, by its name without its properties, the most first."""
        sums: dict[str, int] = {}
        for i, name in enumerate(self.palette):
            if name and (there := self.blocks.count(i)):
                sums[_bare(name)] = sums.get(_bare(name), 0) + there
        return sorted(sums.items(), key=lambda one: (-one[1], one[0]))

    def data(self, x: int, y: int, z: int) -> str | None:
        """What a chest holds, a sign says and the like, as SNBT."""
        return self._data.get(self._at(x, y, z))

    def set_data(self, x: int, y: int, z: int, data: str) -> None:
        """Says what is in the chest at a place: `{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}`."""
        if (at := self._at(x, y, z)) >= 0:
            self._data[at] = data

    def part(self, corner: tuple[int, int, int], size: tuple[int, int, int]) -> "Area":
        """A piece of it, by its corner with the smallest x, y and z and its size: `area.part((0, 0, 0), (16, 4, 16))`."""
        (x, y, z), (width, height, depth) = corner, size
        part = Area(0, 0, 0)
        part.width, part.height, part.depth, part.palette = width, height, depth, self.palette[:]
        for up in range(y, y + height):
            for row in range(z, z + depth):
                start = x + (row + up * self.depth) * self.width
                part.blocks += self.blocks[start:start + width]
        for at, data in self._data.items():
            up, rest = divmod(at, self.width * self.depth)
            row, along = divmod(rest, self.width)
            part.set_data(along - x, up - y, row - z, data)
        return part

    def _whole(self) -> BlockArea:
        """As the server takes it, also in a building."""
        return BlockArea(self.width, self.height, self.depth, self.palette, self.blocks, list(self._data.items()))

    def place(self, at, *, turn="none", mirror="none", updates: bool = False) -> int:
        """Puts it into the world, its corner with the smallest x, y and z at `at`; how many blocks changed."""
        return server.set_blocks(at, self, {"turn": turn, "mirror": mirror, "updates": updates})
