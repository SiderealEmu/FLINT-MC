import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.server.Bootstrap;

/** Decodes every captured clientbound packet with vanilla's own codecs. */
public class Validate {
    /** Loads the vanilla data pack the way a dedicated server does, so data-driven registries
     *  (damage_type, dimension_type, ...) exist and item components are bound. */
    /** Decodes a player save's items with vanilla's own codecs (what vanilla does on login). */
    static void checkPlayer(RegistryAccess.Frozen ra, Path f) throws Exception {
        var tag = net.minecraft.nbt.NbtIo.readCompressed(f, net.minecraft.nbt.NbtAccounter.unlimitedHeap());
        var ops = net.minecraft.resources.RegistryOps.create(net.minecraft.nbt.NbtOps.INSTANCE, ra);
        int ok = 0, bad = 0;
        for (var t : tag.getListOrEmpty("Inventory")) {
            var r = net.minecraft.world.ItemStackWithSlot.CODEC.parse(ops, t);
            if (r.isError()) { bad++; System.out.println("FAIL inventory " + t + ": " + r.error().get().message()); }
            else { ok++; var s = r.getOrThrow(); System.out.println("item slot " + s.slot() + " " + s.stack() + " " + s.stack().getComponentsPatch()); }
        }
        for (var t : tag.getListOrEmpty("EnderItems")) {
            var r = net.minecraft.world.ItemStackWithSlot.CODEC.parse(ops, t);
            if (r.isError()) { bad++; System.out.println("FAIL ender " + t + ": " + r.error().get().message()); }
            else { ok++; System.out.println("ender slot " + r.getOrThrow().slot() + " " + r.getOrThrow().stack()); }
        }
        var eq = tag.getCompoundOrEmpty("equipment");
        for (String k : eq.keySet()) {
            var r = net.minecraft.world.item.ItemStack.CODEC.parse(ops, eq.get(k));
            if (r.isError()) { bad++; System.out.println("FAIL equipment " + k + ": " + r.error().get().message()); }
            else { ok++; System.out.println("equipment " + k + " " + r.getOrThrow()); }
        }
        for (var t : tag.getListOrEmpty("active_effects")) {
            var r = net.minecraft.world.effect.MobEffectInstance.CODEC.parse(ops, t);
            if (r.isError()) { bad++; System.out.println("FAIL effect " + t + ": " + r.error().get().message()); }
            else { ok++; System.out.println("effect " + r.getOrThrow()); }
        }
        System.out.println("ok=" + ok + " bad=" + bad);
    }

    /** Decodes saved maps (data/minecraft/maps: N.dat and last_id.dat) with vanilla codecs. */
    static void checkMaps(RegistryAccess.Frozen ra, Path dir) throws Exception {
        var ops = net.minecraft.resources.RegistryOps.create(net.minecraft.nbt.NbtOps.INSTANCE, ra);
        int ok = 0, bad = 0;
        List<Path> files = new ArrayList<>();
        try (var st = Files.list(dir)) { st.sorted().forEach(files::add); }
        for (Path f : files) {
            String n = f.getFileName().toString();
            var tag = net.minecraft.nbt.NbtIo.readCompressed(f, net.minecraft.nbt.NbtAccounter.unlimitedHeap());
            var data = tag.getCompoundOrEmpty("data");
            if (n.equals("last_id.dat")) {
                var r = net.minecraft.world.level.saveddata.maps.MapIndex.CODEC.parse(ops, data);
                if (r.isError()) { bad++; System.out.println("FAIL last_id: " + r.error().get().message()); }
                else { ok++; System.out.println("last_id map=" + data.getIntOr("map", -99)); }
                continue;
            }
            var r = net.minecraft.world.level.saveddata.maps.MapItemSavedData.CODEC.parse(ops, data);
            if (r.isError()) { bad++; System.out.println("FAIL " + n + ": " + r.error().get().message()); continue; }
            var m = r.getOrThrow();
            int painted = 0;
            for (byte b : m.colors) if (b != 0) painted++;
            var banners = new ArrayList<String>();
            for (var b : m.getBanners()) banners.add(b.pos().toShortString() + "/" + b.color().getSerializedName());
            ok++;
            System.out.println(n + " dimension=" + m.dimension.identifier() + " center=" + m.centerX + "," + m.centerZ + " scale=" + m.scale
                + " locked=" + m.locked + " painted=" + painted + " banners=" + banners);
        }
        System.out.println("ok=" + ok + " bad=" + bad);
    }

    /** Decodes every block entity's items and name in a region directory with vanilla codecs. */
    static void checkRegions(RegistryAccess.Frozen ra, Path dir) throws Exception {
        var ops = net.minecraft.resources.RegistryOps.create(net.minecraft.nbt.NbtOps.INSTANCE, ra);
        int ok = 0, bad = 0;
        var info = new net.minecraft.world.level.chunk.storage.RegionStorageInfo("check", net.minecraft.world.level.Level.OVERWORLD, "chunk");
        try (var files = java.nio.file.Files.list(dir)) {
            for (Path f : files.filter(p -> p.toString().endsWith(".mca")).toList()) {
                var rf = new net.minecraft.world.level.chunk.storage.RegionFile(info, f, dir, false);
                String[] parts = f.getFileName().toString().split("\\.");
                int rx = Integer.parseInt(parts[1]), rz = Integer.parseInt(parts[2]);
                for (int i = 0; i < 1024; i++) {
                    var cp = new net.minecraft.world.level.ChunkPos(rx * 32 + (i & 31), rz * 32 + (i >> 5));
                    if (!rf.doesChunkExist(cp)) continue;
                    try (var in = rf.getChunkDataInputStream(cp)) {
                        if (in == null) continue;
                        var tag = net.minecraft.nbt.NbtIo.read(in);
                        for (var be : tag.getListOrEmpty("block_entities")) {
                            var c = be.asCompound().orElseThrow();
                            String id = c.getStringOr("id", "?");
                            for (var t : c.getListOrEmpty("Items")) {
                                var r = net.minecraft.world.ItemStackWithSlot.CODEC.parse(ops, t);
                                if (r.isError()) { bad++; System.out.println("FAIL " + id + " item " + t + ": " + r.error().get().message()); }
                                else { ok++; System.out.println(id + " at " + c.getIntOr("x", 0) + "," + c.getIntOr("y", 0) + "," + c.getIntOr("z", 0) + " slot " + r.getOrThrow().slot() + " " + r.getOrThrow().stack()); }
                            }
                            if (c.contains("RecipesUsed")) {
                                var codec = com.mojang.serialization.Codec.unboundedMap(net.minecraft.world.item.crafting.Recipe.KEY_CODEC, com.mojang.serialization.Codec.INT);
                                var r = codec.parse(ops, c.get("RecipesUsed"));
                                if (r.isError()) { bad++; System.out.println("FAIL " + id + " RecipesUsed: " + r.error().get().message()); }
                                else { ok++; System.out.println(id + " RecipesUsed " + r.getOrThrow()); }
                            }
                            for (String k : new String[]{"cooking_time_spent", "cooking_total_time", "lit_time_remaining", "lit_total_time", "BrewTime", "Fuel", "total_brew_time", "total_fuel", "TransferCooldown", "crafting_ticks_remaining", "triggered"}) {
                                if (c.contains(k)) System.out.println(id + " " + k + "=" + c.getIntOr(k, -1));
                            }
                            if (c.contains("disabled_slots")) {
                                var t = c.get("disabled_slots");
                                if (t instanceof net.minecraft.nbt.IntArrayTag ia) { ok++; System.out.println(id + " disabled_slots " + java.util.Arrays.toString(ia.getAsIntArray())); }
                                else { bad++; System.out.println("FAIL " + id + " disabled_slots is " + t.getType().getName()); }
                            }
                            if (c.contains("CustomName")) {
                                var r = net.minecraft.network.chat.ComponentSerialization.CODEC.parse(ops, c.get("CustomName"));
                                if (r.isError()) { bad++; System.out.println("FAIL " + id + " name: " + r.error().get().message()); }
                                else { ok++; System.out.println(id + " CustomName " + r.getOrThrow().getString()); }
                            }
                            for (String k : new String[]{"primary_effect", "secondary_effect"}) {
                                if (!c.contains(k)) continue;
                                var r = net.minecraft.core.registries.BuiltInRegistries.MOB_EFFECT.holderByNameCodec().parse(ops, c.get(k));
                                if (r.isError()) { bad++; System.out.println("FAIL " + id + " " + k + ": " + r.error().get().message()); }
                                else { ok++; System.out.println(id + " " + k + " " + r.getOrThrow().getRegisteredName() + " Levels=" + c.getIntOr("Levels", -1)); }
                            }
                            if (c.contains("patterns")) {
                                var r = net.minecraft.world.level.block.entity.BannerPatternLayers.CODEC.parse(ops, c.get("patterns"));
                                if (r.isError()) { bad++; System.out.println("FAIL " + id + " patterns: " + r.error().get().message()); }
                                else { ok++; System.out.println(id + " patterns " + r.getOrThrow().layers().stream().map(l -> l.pattern().getRegisteredName() + "/" + l.color()).toList()); }
                            }
                        }
                    }
                }
                rf.close();
            }
        }
        System.out.println("ok=" + ok + " bad=" + bad);
    }

    static net.minecraft.server.packs.resources.ResourceManager RM;

    /** `--chunk <capture of level_chunk_with_light> <sections>`: decode the chunk's sections
     *  with vanilla's codecs (the count is the dimension's height / 16) and print what each
     *  section holds, bottom up. Leftover bytes mean the section count or format is wrong. */
    static void checkChunk(RegistryAccess.Frozen ra, Path f, int sections) throws Exception {
        ProtocolInfo<?> play = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(ra));
        String n = f.getFileName().toString();
        int id = Integer.parseInt(n.replace(".bin", "").split("_")[2], 16);
        ByteBuf buf = Unpooled.buffer();
        new FriendlyByteBuf(buf).writeVarInt(id);
        buf.writeBytes(Files.readAllBytes(f));
        var pk = (net.minecraft.network.protocol.game.ClientboundLevelChunkWithLightPacket) ((net.minecraft.network.codec.StreamCodec<ByteBuf, Object>) (net.minecraft.network.codec.StreamCodec) play.codec()).decode(buf);
        var data = pk.chunkData().getReadBuffer();
        var factory = net.minecraft.world.level.chunk.PalettedContainerFactory.create(ra);
        System.out.println("chunk " + pk.x() + "," + pk.z() + " light sky=" + pk.lightData().skyYMask() + " block=" + pk.lightData().blockYMask());
        for (int i = 0; i < sections; i++) {
            var sec = new net.minecraft.world.level.chunk.LevelChunkSection(factory);
            sec.read(data);
            java.util.Map<String, Integer> count = new java.util.TreeMap<>();
            for (int y = 0; y < 16; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) {
                String b = net.minecraft.core.registries.BuiltInRegistries.BLOCK.getKey(sec.getBlockState(x, y, z).getBlock()).getPath();
                count.merge(b, 1, Integer::sum);
            }
            System.out.println("section " + i + " " + count);
        }
        System.out.println("leftover " + data.readableBytes());
    }

    static RegistryAccess DIMENSIONS; // packs' own dimensions

    // Vanilla's registries, with the data packs in the folder VALIDATE_PACKS names if it is set.
    static RegistryAccess.Frozen fullRegistries() throws Exception {
        String own = System.getenv("VALIDATE_PACKS");
        var repo = own == null ? net.minecraft.server.packs.repository.ServerPacksSource.createVanillaTrustedRepository()
            : net.minecraft.server.packs.repository.ServerPacksSource.createPackRepository(Path.of(own), new net.minecraft.world.level.validation.DirectoryValidator(p -> true));
        var pack = new net.minecraft.server.WorldLoader.PackConfig(repo, net.minecraft.world.level.WorldDataConfiguration.DEFAULT, false, true);
        var init = new net.minecraft.server.WorldLoader.InitConfig(pack, net.minecraft.commands.Commands.CommandSelection.DEDICATED, net.minecraft.server.permissions.LevelBasedPermissionSet.OWNER);
        java.util.concurrent.Executor ex = Runnable::run;
        return net.minecraft.server.WorldLoader.<Object, RegistryAccess.Frozen>load(init,
            ctx -> new net.minecraft.server.WorldLoader.DataLoadOutput<>(new Object(), ctx.datapackDimensions()),
            (rm, res, layers, d) -> { RM = rm; DIMENSIONS = layers.getLayer(net.minecraft.server.RegistryLayer.DIMENSIONS); res.updateComponentsAndStaticRegistryTags(); return layers.compositeAccess(); },
            ex, ex).get();
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        RegistryAccess.Frozen ra = fullRegistries();
        if (args[0].equals("--player")) { checkPlayer(ra, Path.of(args[1])); return; }
        if (args[0].equals("--regions")) { checkRegions(ra, Path.of(args[1])); return; }
        if (args[0].equals("--maps")) { checkMaps(ra, Path.of(args[1])); return; }
        if (args[0].equals("--chunk")) { checkChunk(ra, Path.of(args[1]), Integer.parseInt(args[2])); return; }
        ProtocolInfo<?> play = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(ra));
        int ok = 0, bad = 0, skipped = 0;
        List<Path> files = new ArrayList<>();
        try (var s = Files.list(Path.of(args[0]))) { s.sorted().forEach(files::add); }
        for (Path f : files) {
            String n = f.getFileName().toString();
            String[] p = n.replace(".bin", "").split("_");
            String phase = p[1];
            int id = Integer.parseInt(p[2], 16);
            ProtocolInfo<?> proto = switch (phase) {
                case "login" -> LoginProtocols.CLIENTBOUND;
                case "config" -> ConfigurationProtocols.CLIENTBOUND;
                case "play" -> play;
                default -> null;
            };
            if (proto == null) { skipped++; continue; }
            byte[] body = Files.readAllBytes(f);
            ByteBuf buf = Unpooled.buffer();
            new FriendlyByteBuf(buf).writeVarInt(id);
            buf.writeBytes(body);
            try {
                Object pk = ((io.netty.handler.codec.DecoderException) null == null ? ((net.minecraft.network.codec.StreamCodec<ByteBuf, Object>) (net.minecraft.network.codec.StreamCodec) proto.codec()).decode(buf) : null);
                if (buf.readableBytes() != 0) {
                    bad++;
                    System.out.println("TRAILING " + n + " " + buf.readableBytes() + " bytes after " + pk.getClass().getSimpleName());
                } else {
                    ok++;
                    if (args.length > 1) System.out.println("ok " + n + " " + pk);
                }
            } catch (Throwable t) {
                String msg = String.valueOf(t);
                if (msg.contains("dimension_type") || msg.contains("Unknown registry") || msg.contains("worldgen")) { skipped++; System.out.println("SKIP(needs world registries) " + n); continue; }
                bad++;
                Throwable c = t; StringBuilder sb = new StringBuilder(String.valueOf(t));
                while (c.getCause() != null && c.getCause() != c) { c = c.getCause(); sb.append(" <- ").append(c); }
                System.out.println("FAIL " + n + ": " + sb);
            }
        }
        System.out.println("ok=" + ok + " bad=" + bad + " skipped=" + skipped);
    }
}
