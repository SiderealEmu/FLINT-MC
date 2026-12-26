"""For Flint's own tests: land of the plugin's own, areas of blocks and buildings, and whether they add up."""

import math

from flint_plugin import AreaPlacing, BlockPos, Building, BuildingEntity, ItemMenu, ItemStack, JobError, MenuItem, MenuKeeping, NewWorld, OpenSlot, OwnLand
from flint_plugin import Area, Dice, Noise, Refuse, ServerError, WorldGround, building_parts, command, job, land, open_menu, server, sleep


def same(got, want):
    if got != want:
        raise ValueError(f"{got!r} is not {want!r}")


@job
def total(given: int | str) -> str:
    if not isinstance(given, int):
        raise TypeError(f"no number: {given}")
    return f"sum {sum(range(given + 1))}"


@land
def gentle(chunk):
    hills = Noise(chunk.seed, 4)
    for x, z in chunk.columns():
        chunk.fill(x, z, -math.inf, 70 + math.floor(hills.at(x / 50, z / 50) * 20), "stone")
    chunk.dress()
    # A floor over four chunks, of which each makes its own part.
    chunk.fill_box((-20, 100, -20), (20, 100, 20), "oak_planks")
    chunk.set(3, 101, -2, "chest[facing=east]")
    chunk.contents(3, 101, -2, '{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}')


@command
def sums(call):
    dice = Dice(-1, 3, -4, 9)
    same([dice.throw() for _ in range(3)], [3_256_867_271, 1_349_137_909, 1_475_694_183])
    same(f"{Noise(1 << 40 | 99, 3).at3(1.25, -7.5, 1000.125):.12f}", "-0.156054760729")
    parts()
    call.reply("sums: right")


@command("job")
async def jobs(call):
    call.reply(f"job: {await total(1000)}")
    try:
        await total("many")
    except JobError as error:
        call.reply(f"job: {str(error).splitlines()[0]}")


def stone(*slots):
    return [MenuItem(slot, ItemStack("minecraft:stone")) for slot in slots]


@command
async def look(call):
    if not call.player:
        raise Refuse("Only a player can do that")
    first = open_menu(call.player, ItemMenu("First", 1, stone(0, 1, 2), [OpenSlot(8)], MenuKeeping.HAND_OVER))
    async for click in first:
        if click.slot == 2:
            break
        call.reply(f"first: {click.slot}")
        # (What is clicked meanwhile waits.)
        if click.slot == 0:
            await sleep(20)
        else:
            first.close()
    else:
        call.reply(f"the first is gone, with {first.items[0].item.count} emeralds")
        return
    # Another takes its place, which ends the first.
    second = open_menu(call.player, ItemMenu("Second", 1, stone(0)))
    end = await first.click()
    first.close()
    call.reply(f"the first is gone: {str(end is None).lower()}, the second is not")
    while click := await second.click():
        call.reply(f"second: {click.slot} {click.click.name.lower()}")
    server.broadcast("the second is gone")


@command("land")
async def own_land(call):
    world = server.create_world(NewWorld("hills", WorldGround.Own(OwnLand("gentle", ["meadow"]))))
    server.hold_chunks([(i % 6 - 3, i // 6 - 3, world) for i in range(36)])
    for left in reversed(range(200)):
        try:
            floor = Area.read((-20, 100, -20, world), (20, 101, 20, world))
            break
        except ServerError:
            if not left:
                raise
            await sleep(1)
    same("bread" in (floor.data(23, 1, 18) or ""), True)
    call.reply(f"made: {floor.count()[0]} {floor[23, 1, 18]}")

    floor.replace("oak_planks", "glass")
    changed = floor.place((-20, 110, -20, world), turn="right")
    call.reply(f"placed: {changed}, {server.get_block((20 - 18, 111, -20 + 23, world))}")

    house = server.read_building(server.write_building(Building(floor), "schematic"))
    pieces = building_parts((-20, 120, -20, world), house)
    placed = sum(server.place_building(at, piece, AreaPlacing()) for at, piece in pieces)
    call.reply(f"built: {placed} in {len(pieces)} parts, {server.get_block((3, 121, -2, world))}")
    server.remove_world(world)


def parts():
    """Pieces lie where the whole would, however it is turned."""
    area = Area(40, 2, 35)
    area.blocks = [area.kind(f"b{i % 97}") for i in range(len(area.blocks))]
    area.set_data(39, 1, 34, "{a:1}")
    whole = Building(area, [BuildingEntity(33.5, 1, 34.9, '{id:"cow"}')])
    at = BlockPos(-5, 31, 100)
    for turn in ("none", "right", "around", "left"):
        for mirror in ("none", "left-right", "front-back"):
            pieces = building_parts(at, whole, turn=turn, mirror=mirror)
            same(put(pieces, turn, mirror) == put([(at, whole)], turn, mirror), True)
            same(len(pieces[-1][1].entities), 1)
            same(sum(len(Area.of(piece.area)._data) for _, piece in pieces), 1)


def put(pieces, turn, mirror):
    """Where every block goes: mirrored first, then turned, the way of the game."""
    world = {}
    for at, piece in pieces:
        area = Area.of(piece.area)
        w, d = area.width, area.depth
        for i, kind in enumerate(area.blocks):
            if not area.palette[kind]:
                continue
            y, rest = divmod(i, w * d)
            z, x = divmod(rest, w)
            if mirror == "front-back":
                x = w - 1 - x
            elif mirror == "left-right":
                z = d - 1 - z
            x, z = {"none": (x, z), "right": (d - 1 - z, x), "around": (w - 1 - x, d - 1 - z), "left": (z, w - 1 - x)}[turn]
            place = at.x + x, at.y + y, at.z + z
            same(place in world, False)
            world[place] = area.palette[kind]
    return world
