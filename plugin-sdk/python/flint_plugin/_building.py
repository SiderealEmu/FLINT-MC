"""Large buildings, cut into parts. The same as in the Rust SDK (src/building.rs)."""

from collections.abc import Iterator
from copy import copy
from math import floor

from ._area import Area
from ._convert import convert
from .types import BlockPos, Building

# How wide, high and deep a part is at most: chunks and their sections are 16 wide, so no part cuts one in two.
PART = 32


def _pieces(start: int, long: int) -> list[tuple[int, int]]:
    """Where the parts of something begin, from where it does, and how long each is."""
    ends = [*range((start // PART + 1) * PART, start + long, PART), start + long]
    return [(a - start, b - a) for a, b in zip([start, *ends], ends) if b > a]


def _cuts(area: Area, at: BlockPos, turn: str, mirror: str) -> Iterator[tuple[BlockPos, tuple, tuple]]:
    """Where each part of an area goes that is put down at `at`, its lowest corner in the area and its size there."""
    width, depth = area.width, area.depth
    wide, deep = (depth, width) if turn in ("RIGHT", "LEFT") else (width, depth)
    for y, h in _pieces(at.y, area.height):
        for z, d in _pieces(at.z, deep):
            for x, w in _pieces(at.x, wide):
                # Back to how it lies in the area: turned first, then mirrored.
                fx, fz, fw, fd = {
                    "NONE": (x, z, w, d),
                    "RIGHT": (z, depth - x - w, d, w),
                    "AROUND": (width - x - w, depth - z - d, w, d),
                    "LEFT": (width - z - d, x, d, w),
                }[turn]
                if mirror == "LEFT_RIGHT":
                    fz = depth - fz - fd
                elif mirror == "FRONT_BACK":
                    fx = width - fx - fw
                yield BlockPos(at.x + x, at.y + y, at.z + z, at.dimension), (fx, y, fz), (fw, h, fd)


def building_parts(at, what: Building, *, turn="none", mirror="none") -> list[tuple[BlockPos, Building]]:
    """A large building in parts to put down over several ticks, so that the game goes on smoothly.

    Each is a place and a building for `server.place_building(at, what, how)`, with the same `turn` and `mirror`
    and in this order. The last ones hold what lives in it, which needs its walls.
    """
    at = convert("BlockPos", at, "at")
    turn, mirror = convert("TemplateTurn", turn, "turn").name, convert("TemplateMirror", mirror, "mirror").name
    area = Area.of(what.area)
    blocks, living = [], []
    for to, start, size in _cuts(area, at, turn, mirror):
        blocks.append((to, Building(area.part(start, size)._whole())))
        if start[1] > 0:
            continue

        # What lives above this piece of its floor. (What hangs over the edge is of the edge.)
        def lies(v: float, k: int, whole: int) -> bool:
            return start[k] <= min(max(floor(v), 0), whole - 1) < start[k] + size[k]

        here = [copy(e) for e in what.entities if lies(e.x, 0, area.width) and lies(e.z, 2, area.depth)]
        if here:
            for e in here:
                e.x, e.z = e.x - start[0], e.z - start[2]
            living.append((BlockPos(to.x, at.y, to.z, to.dimension), Building(Area(size[0], 1, size[2])._whole(), here)))
    return blocks + living
