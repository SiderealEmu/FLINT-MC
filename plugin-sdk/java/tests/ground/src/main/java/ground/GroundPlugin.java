package ground;

import flint.*;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;

/** For Flint's own tests: land of the plugin's own, areas of blocks and buildings, and whether they add up. */
public class GroundPlugin extends Plugin {
    private Dimension world;

    @Override
    public void onEnable() {
        new Command("sums").run(call -> {
            sums();
            again(call.player());
            parts(call, 0);
        });
        new Command("job").aliases("work").run(call -> {
            Jobs.start("sum", "1000".getBytes(), end -> call.reply("job: " + new String(end.value())));
            Jobs.start("sum", "many".getBytes(), end -> call.reply("job: " + end.error().lines().findFirst().orElse("")));
        });
        new Command("look").run(call -> look(call, call.player()));
        new Command("land").run(call -> {
            world = Server.createWorld(new NewWorld("hills", WorldGround.own(new OwnLand("gentle").withBiomes("meadow"))));
            var chunks = new ArrayList<ChunkPos>();
            for (int i = 0; i < 36; i++) chunks.add(new ChunkPos(i % 6 - 3, i / 6 - 3).withDimension(world));
            Server.holdChunks(chunks);
            waitFor(call, 200);
        });
    }

    private static List<MenuItem> stone(int... slots) {
        return IntStream.of(slots).mapToObj(slot -> new MenuItem(slot, new ItemStack("minecraft:stone"))).toList();
    }

    /** Menus whose clicks go to a function. */
    private static void look(CommandCall call, Player player) {
        OpenMenu first = Menus.open(player, new ItemMenu("First", 1).withItems(stone(0, 1, 2)).withOpen(new OpenSlot(8)).withKeeping(MenuKeeping.HAND_OVER));
        first.onClick(click -> {
            if (click.slot() == 2) {
                // Another takes its place, which ends the first.
                OpenMenu second = Menus.open(player, new ItemMenu("Second", 1).withItems(stone(0)));
                second.onClick(other -> call.reply("second: " + other.slot() + " " + other.click().name().toLowerCase()));
                second.onClose(items -> Server.broadcast("the second is gone"));
                first.onClose(items -> {
                    first.close();
                    call.reply("the first is gone: true, the second is not");
                });
                return;
            }
            call.reply("first: " + click.slot());
            if (click.slot() == 1) first.close();
        });
        first.onClose(items -> call.reply("the first is gone, with " + first.items().get(0).item().count() + " emeralds"));
    }

    @Override
    public JobEnd runJob(String name, byte[] input) {
        int sum = 0;
        for (int i = Integer.parseInt(new String(input)); i > 0; i--) sum += i;
        return JobEnd.done((name + " " + sum).getBytes());
    }

    @Override
    public ChunkOutcome makeChunk(WantedChunk wanted) {
        if (wanted.x() == 0 && wanted.z() == 0) check(new LandChunk(wanted));
        var chunk = new LandChunk(wanted);
        var hills = new Noise(chunk.seed(), 4);
        chunk.columns((x, z) -> chunk.fill(x, z, chunk.minY(), 70 + (int) (hills.at(x / 50.0, z / 50.0) * 20), "stone"));
        chunk.dress();
        // A floor over four chunks, of which each makes its own part.
        chunk.fillBox(-20, 100, -20, 20, 100, 20, "oak_planks");
        chunk.set(3, 101, -2, "chest[facing=east]");
        chunk.setContents(3, 101, -2, "{Items:[{Slot:0b,id:\"minecraft:bread\",count:3}]}");
        return chunk.made();
    }

    private static void check(LandChunk chunk) {
        chunk.setBiome(5, 15, 2);
        chunk.setBiome(0, -57, 0, 1);
        chunk.fill(3, 4, -70, -60, "stone");
        chunk.set(3, -64, 40, "stone");
        same(chunk.top(3, 4), -60);
        same(chunk.top(4, 4) == null && chunk.get(3, -64, 40) == null, true);
        var made = chunk.made().made();
        same(made.blocks().length + " " + made.biomes().length + " " + made.biomes()[13] + made.biomes()[16] + made.biomes()[95 * 16 + 13], 5 * 256 + " " + 96 * 16 + " 212");
    }

    private BlockPos at(int x, int y, int z) {
        return new BlockPos(world, x, y, z);
    }

    private void waitFor(CommandCall call, int ticks) {
        BlockArea floor;
        try {
            floor = BlockArea.read(at(-20, 100, -20), at(20, 101, 20));
        } catch (ServerError e) {
            if (ticks == 0) throw e;
            Timers.after(1, () -> waitFor(call, ticks - 1));
            return;
        }
        same(floor.contents(23, 1, 18).contains("bread"), true);
        call.reply("made: " + floor.count().get(0) + " " + floor.get(23, 1, 18));

        floor.replace("oak_planks", "glass");
        int changed = floor.place(at(-20, 110, -20), new AreaPlacing().withTurn(TemplateTurn.RIGHT));
        call.reply("placed: " + changed + ", " + at(20 - 18, 111, -20 + 23).block());

        var house = Building.read(new Building(floor).write(BuildingFormat.SCHEMATIC));
        var parts = house.parts(at(-20, 120, -20), new AreaPlacing());
        int sum = 0;
        for (var part : parts) sum += part.what().place(part.at());
        call.reply("built: " + sum + " in " + parts.size() + " parts, " + at(3, 121, -2).block());
        Server.removeWorld(world);
    }

    private static void same(Object got, Object want) {
        if (!want.equals(got)) throw new IllegalStateException(got + " is not " + want);
    }

    /** A player is the same one, however they were when each was made. */
    private static void again(Player player) {
        var playing = new java.util.HashSet<>(List.of(player));
        player.setFood(player.food() - 3);
        Player now = Server.getPlayer(player.id());
        same(now.food(), player.food() - 3);
        same(now, player);
        same(playing.contains(now), true);
        same(playing.stream().map(Player::name).toList(), List.of(player.name()));
    }

    /** What the SDKs for other languages work out, too. */
    private static void sums() {
        var dice = new Dice(-1, 3, -4, 9);
        same(List.of(dice.roll(), dice.roll(), dice.roll()), List.of((int) 3_256_867_271L, 1_349_137_909, 1_475_694_183));
        same(Math.round(new Noise(1L << 40 | 99, 3).at(1.25, -7.5, 1000.125) * 1e12), -156_054_760_729L);
        same(new Noise(3, 1).at(4, -2, 9), 0.0);
        // What the noise remembers of other places makes no difference.
        var kept = new Noise(7, 3);
        for (int i = 0; i < 1000; i++) {
            double x = i * 37 % 101 / 7.0 - 5, y = i % 3 == 0 ? 0 : i % 29 / 5.0 - 2, z = i * 53 % 97 / 9.0;
            same(kept.at(x, y, z), new Noise(7, 3).at(x, y, z));
        }

        var a = new BlockArea(4, 1, 1);
        String[] row = {"oak_stairs[facing=east]", "oak_stairs[facing=west]", "minecraft:oak_planks", ""};
        for (int x = 0; x < 4; x++) a.set(x, 0, 0, row[x]);
        a.setContents(1, 0, 0, "{a:1}");
        var b = a.duplicate();
        same(b.replace("oak_stairs[facing=west]", "stone"), 1);
        same(b.data().size() + b.replace("glass", "stone"), 0);
        same(List.of(b.get(0, 0, 0), b.get(1, 0, 0), b.get(3, 0, 0), b.get(4, 0, 0)), List.of("minecraft:oak_stairs[facing=east]", "minecraft:stone", "", ""));
        same(a.replace("oak_stairs", "stone"), 2);
        same(a.count(), List.of(new Pair<>("minecraft:stone", 2), new Pair<>("minecraft:oak_planks", 1)));
    }

    /** Pieces lie where the whole would, however it is turned. (One way in a tick: all at once is much for a slow computer.) */
    private static void parts(CommandCall call, int way) {
        int turns = TemplateTurn.values().length;
        if (way == turns * TemplateMirror.values().length) {
            call.reply("sums: right");
            return;
        }
        var area = new BlockArea(70, 3, 41);
        for (int i = 0; i < area.blocks().length; i++) area.blocks()[i] = area.kind("b" + i % 97);
        area.setContents(69, 2, 40, "{a:1}");
        var whole = new Building(area).withEntities(new BuildingEntity(33.5, 2, 40.9, "{id:\"cow\"}"));
        var at = new BlockPos(-5, 31, 100);
        var how = new AreaPlacing().withTurn(TemplateTurn.values()[way % turns]).withMirror(TemplateMirror.values()[way / turns]);
        var parts = whole.parts(at, how);
        same(put(parts, how), put(List.of(new Building.Piece(at, whole)), how));
        same(parts.get(parts.size() - 1).what().entities().size(), 1);
        Timers.after(1, () -> parts(call, way + 1));
    }

    private static Map<BlockPos, String> put(List<Building.Piece> list, AreaPlacing how) {
        var world = new HashMap<BlockPos, String>();
        for (var piece : list) {
            BlockArea area = piece.what().area();
            int w = area.width(), d = area.depth();
            for (int i = 0; i < area.blocks().length; i++) {
                int x = i % w, y = i / (w * d), z = i / w % d;
                String block = area.get(x, y, z);
                if (block.isEmpty()) continue;
                // Mirrored first, then turned: the way of the game.
                int mx = how.mirror() == TemplateMirror.FRONT_BACK ? w - 1 - x : x, mz = how.mirror() == TemplateMirror.LEFT_RIGHT ? d - 1 - z : z;
                BlockPos to = switch (how.turn()) {
                    case NONE -> piece.at().offset(mx, y, mz);
                    case RIGHT -> piece.at().offset(d - 1 - mz, y, mx);
                    case AROUND -> piece.at().offset(w - 1 - mx, y, d - 1 - mz);
                    case LEFT -> piece.at().offset(mz, y, w - 1 - mx);
                };
                same(world.put(to, block) == null, true);
            }
        }
        return world;
    }
}
