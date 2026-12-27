"""Land a plugin makes itself: a chunk to put blocks into, smooth random numbers for hills, and dice
that fall the same way each time. (The Rust SDK has the same, in src/land.rs, and all make the
same land of the same seed.)"""

import json
import math

from .types import MadeChunk

lands = {}


def land(run):
    """Makes the chunks of worlds whose land is the plugin's own: `@land` before a function `hills(chunk)`
    is for `server.create_world(NewWorld("hills", WorldGround.Own(OwnLand("hills"))))`.

    Several copies of the plugin do it on other cores, and the game is not there. A chunk has to be the
    same whenever it is made.
    """
    if run.__name__ in lands:
        raise ValueError(f"there are two lands `{run.__name__}`")
    lands[run.__name__] = run
    return run


class LandChunk:
    """A chunk of a world whose land the plugin makes. Blocks go by their place in the world; what lies
    in another chunk is left out, so a tower at the edge can be built by each of the chunks it stands
    in, whole. A block is written as `server.set_block` takes it."""

    def __init__(self, wanted):
        #: The world's id, and which land it is to be.
        self.world: str = wanted.world
        self.land: str = wanted.land
        self.seed: int = wanted.seed
        #: Which chunk: its blocks begin at 16 times this.
        self.x: int = wanted.x
        self.z: int = wanted.z
        #: The lowest y, and how many blocks there are from there up.
        self.min_y: int = wanted.min_y
        self.height: int = wanted.height
        self._palette = ["minecraft:air"]
        self._places = {"minecraft:air": 0, "air": 0}
        self._blocks = [0] * (self.height * 256)
        self._layers = 0
        self._contents = []
        self._biomes = bytearray()
        self._dressed = False

    def made(self) -> MadeChunk:
        return MadeChunk(self._palette, self._blocks[: self._layers * 256], self._contents, bytes(self._biomes), self._dressed)

    def columns(self):
        """The (x, z) of all its 256 columns, in the world."""
        x0, z0 = self.x * 16, self.z * 16
        return [(x, z) for z in range(z0, z0 + 16) for x in range(x0, x0 + 16)]

    def dice(self, salt: int = 0) -> "Dice":
        """Dice for this chunk, which fall the same way whenever it is made. Another `salt` for other things."""
        return Dice(self.seed, self.x, self.z, salt)

    def _kind(self, block: str) -> int:
        at = self._places.get(block)
        if at is None:
            if not isinstance(block, str):
                raise TypeError(f"a block is a text such as 'stone', not {block!r}")
            at = self._places[block] = len(self._palette)
            self._palette.append(block)
        return at

    def _place(self, x: int, y: float, z: int) -> int:
        """The place of a block in the list, or -1: it is in another chunk."""
        layer = math.floor(y) - self.min_y
        if x >> 4 != self.x or z >> 4 != self.z or not 0 <= layer < self.height:
            return -1
        return layer * 256 + (z & 15) * 16 + (x & 15)

    def set(self, x: int, y: int, z: int, block: str) -> None:
        kind, at = self._kind(block), self._place(x, y, z)
        if at < 0:
            return
        self._blocks[at] = kind
        if kind:
            self._layers = max(self._layers, (at >> 8) + 1)

    def fill(self, x: int, z: int, low: float, high: float, block: str) -> None:
        """A column from one y to another, both included: `chunk.fill(x, z, -math.inf, 60, "stone")`."""
        kind = self._kind(block)
        least, most = self.min_y, self.min_y + self.height - 1
        if x >> 4 != self.x or z >> 4 != self.z:
            return
        first, last = math.floor(max(min(low, high), least)) - least, math.floor(min(max(low, high), most)) - least
        if first > last:
            return
        column = (z & 15) * 16 + (x & 15)
        self._blocks[first * 256 + column : last * 256 + column + 1 : 256] = [kind] * (last - first + 1)
        if kind:
            self._layers = max(self._layers, last + 1)

    def fill_box(self, start: tuple[int, float, int], end: tuple[int, float, int], block: str) -> None:
        """A box from one corner to the other, both included."""
        kind = self._kind(block)
        cx, cz = self.x * 16, self.z * 16
        limits = ((cx, cx + 15), (self.min_y, self.min_y + self.height - 1), (cz, cz + 15))
        spans = [(math.floor(max(min(a, b), least)), math.floor(min(max(a, b), most))) for a, b, (least, most) in zip(start, end, limits)]
        if any(low > high for low, high in spans):
            return
        (x0, x1), (y0, y1), (z0, z1) = spans
        row = [kind] * (x1 - x0 + 1)
        for layer in range(y0 - self.min_y, y1 - self.min_y + 1):
            for z in range(z0 - cz, z1 - cz + 1):
                at = layer * 256 + z * 16 + x0 - cx
                self._blocks[at : at + len(row)] = row
        if kind:
            self._layers = max(self._layers, y1 - self.min_y + 1)

    def get(self, x: int, y: int, z: int) -> str | None:
        """What was put there. None: it is in another chunk."""
        at = self._place(x, y, z)
        return None if at < 0 else self._palette[self._blocks[at]]

    def top(self, x: int, z: int) -> int | None:
        """The highest block of a column that is not air."""
        at = self._place(x, self.min_y, z)
        if at < 0:
            return None
        for layer in range(self._layers - 1, -1, -1):
            if self._blocks[layer * 256 + at]:
                return self.min_y + layer
        return None

    def contents(self, x: int, y: int, z: int, data: str | dict) -> None:
        """What is in a block that was put there: `{"LootTable": "minecraft:chests/simple_dungeon"}`."""
        at = self._place(x, y, z)
        if 0 <= at < self._layers * 256:
            self._contents.append((at, data if isinstance(data, str) else json.dumps(data, ensure_ascii=False)))

    def biome(self, x: int, z: int, biome: int) -> None:
        """The biome of a column, by its place in the world's `biomes`; `biome_at` for one height alone."""
        if self._place(x, self.min_y, z) < 0:
            return
        if not self._biomes:
            self._biomes = bytearray(16)
        for at in range(((z & 15) >> 2) * 4 + ((x & 15) >> 2), len(self._biomes), 16):
            self._biomes[at] = biome

    def biome_at(self, x: int, y: int, z: int, biome: int) -> None:
        if self._place(x, y, z) < 0:
            return
        if not self._biomes:
            self._biomes = bytearray(16)
        if len(self._biomes) == 16:
            self._biomes *= self.height // 4
        self._biomes[((math.floor(y) - self.min_y) >> 2) * 16 + ((z & 15) >> 2) * 4 + ((x & 15) >> 2)] = biome

    def dress(self) -> None:
        """Has the game put the ground on all `stone` that belongs to the biome: grass, earth, sand, bedrock."""
        self._dressed = True


_ALL = 0xFFFFFFFF


def _mix(h: int) -> int:
    """Every bit of a number counts for all of what comes out."""
    h = (h ^ h >> 16) * 0x85EBCA6B & _ALL
    h = (h ^ h >> 13) * 0xC2B2AE35 & _ALL
    return h ^ h >> 16


def _hash(seed: int, x: int, y: int, z: int) -> int:
    return _mix((seed ^ x * 0x8DA6B343 ^ y * 0xD8163841 ^ z * 0xCB1AB31F) & _ALL)


def _fold(seed: int) -> int:
    whole = seed & 0xFFFFFFFFFFFFFFFF
    return whole & _ALL ^ _mix(whole >> 32)


def _direction(h: int) -> tuple[float, float, float]:
    """One of the twelve directions from the middle of a cube to its edges."""
    one, other = -1.0 if h & 1 else 1.0, -1.0 if h & 2 else 1.0
    if h < 4:
        return one, other, 0.0
    if h < 8:
        return one, 0.0, other
    return (other, one, 0.0) if h in (12, 14) else (0.0, one, other)


_DIRECTIONS = [_direction(h) for h in range(16)]
#: How many cubes of an octave are remembered at most.
_CUBES = 256


class Noise:
    """Numbers between -1 and 1 that change smoothly from place to place (Perlin's noise): for hills and caves."""

    def __init__(self, seed: int, octaves: int = 1):
        """Each next octave is twice as fine and counts half as much: 1 is round hills, 5 rough ones."""
        first = _fold(seed)
        # With each octave's seed the cubes that were asked for: where their corners point, on a plane and in space.
        # (Land is asked for block by block, and hundreds of them lie in the same cube.)
        self._octaves = [(_mix(first + o * 0x9E3779B9 & _ALL), {}, {}) for o in range(max(octaves, 1))]

    def at(self, x: float, z: float) -> float:
        total, most, weight, fine = 0.0, 0.0, 1.0, 1.0
        floor = math.floor
        for seed, cubes, _ in self._octaves:
            px, pz = x * fine, z * fine
            ix, iz = floor(px), floor(pz)
            cube = cubes.get((ix, iz))
            if cube is None:
                if len(cubes) >= _CUBES:
                    cubes.clear()
                corners = (_DIRECTIONS[_hash(seed, ix + dx, 0, iz + dz) & 15] for dz in (0, 1) for dx in (0, 1))
                cube = cubes[ix, iz] = tuple(c for x, _, z in corners for c in (x, z))
            ax, az, bx, bz, cx, cz, dx, dz = cube
            fx, fz = px - ix, pz - iz
            gx, gz = fx - 1, fz - 1
            u = fx * fx * fx * (fx * (fx * 6 - 15) + 10)
            near = ax * fx + az * fz
            near += (bx * gx + bz * fz - near) * u
            far = cx * fx + cz * gz
            far += (dx * gx + dz * gz - far) * u
            total += weight * (near + (far - near) * (fz * fz * fz * (fz * (fz * 6 - 15) + 10)))
            most += weight
            weight /= 2
            fine *= 2
        return min(max(total / most, -1.0), 1.0)

    def at3(self, x: float, y: float, z: float) -> float:
        total, most, weight, fine = 0.0, 0.0, 1.0, 1.0
        for seed, _, cubes in self._octaves:
            total += weight * _perlin(seed, cubes, x * fine, y * fine, z * fine)
            most += weight
            weight /= 2
            fine *= 2
        return min(max(total / most, -1.0), 1.0)


def _ease(t: float) -> float:
    return t * t * t * (t * (t * 6 - 15) + 10)


def _perlin(seed: int, cubes: dict, x: float, y: float, z: float) -> float:
    ix, iy, iz = math.floor(x), math.floor(y), math.floor(z)
    # By its lower and its upper half.
    cube = cubes.get((ix, iy, iz))
    if cube is None:
        if len(cubes) >= _CUBES:
            cubes.clear()
        corners = [_DIRECTIONS[_hash(seed, ix + dx, iy + dy, iz + dz) & 15] for dy in (0, 1) for dz in (0, 1) for dx in (0, 1)]
        cube = cubes[ix, iy, iz] = corners[:4], corners[4:]
    fx, fy, fz = x - ix, y - iy, z - iz
    u, w = _ease(fx), _ease(fz)

    def floor(half, y):
        (ax, ay, az), (bx, by, bz), (cx, cy, cz), (dx, dy, dz) = half
        gx, gz = fx - 1, fz - 1
        near = ax * fx + ay * y + az * fz
        near += (bx * gx + by * y + bz * fz - near) * u
        far = cx * fx + cy * y + cz * gz
        far += (dx * gx + dy * y + dz * gz - far) * u
        return near + (far - near) * w

    below = floor(cube[0], fy)
    return below if fy == 0 else below + (floor(cube[1], fy - 1) - below) * _ease(fy)


class Dice:
    """Dice that fall the same way each time they are thrown in the same place of the same world."""

    def __init__(self, seed: int, x: int, z: int, salt: int = 0):
        self._state = _hash(_fold(seed), x, salt, z)

    def throw(self) -> int:
        """Any whole number up to 4294967295."""
        self._state = s = self._state + 0x6D2B79F5 & _ALL
        t = (s ^ s >> 15) * (s | 1) & _ALL
        t ^= t + ((t ^ t >> 7) * (t | 61) & _ALL) & _ALL
        return t ^ t >> 14

    def below(self, n: int) -> int:
        """From 0 to below `n`."""
        return self.throw() * n >> 32

    def between(self, low: int, high: int) -> int:
        """From one number to another, both included."""
        return low + self.below(max(high - low, 0) + 1)

    def chance(self, often: float) -> bool:
        """True this often: 0.25 is one time in four."""
        return self.throw() < often * 0x100000000

    def pick(self, of):
        return of[self.below(len(of))]
