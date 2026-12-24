import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundLightUpdatePacketData;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.LightChunkGetter;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.level.material.FluidState;

/**
 * The blocks and the light two Java clients end up with, worked out by vanilla's own light engine from what they were
 * sent: do they see the same? What `ClientChunkCache` and `ClientPacketListener` do with chunks, light and blocks is
 * done here with the game's own classes, without a level or a window.
 *
 *   java -cp server.jar:libraries:. ClientLight WATCHER NEWCOMER     (the folders tools/javabot.py writes packets to)
 *
 * Compared are the chunks the newcomer draws: those within the view distance that have all the chunks around them. roam_watch.py runs it.
 * FRAME=0 leaves out what only comes of a client that is behind; TRACE=x,y,z tells how the light came about somewhere.
 */
public class ClientLight implements LightChunkGetter {
    static final LevelHeightAccessor HEIGHT = LevelHeightAccessor.create(-64, 384);
    static PalettedContainerFactory factory;

    final LevelLightEngine light = new LevelLightEngine(this, true, true);
    final Map<Integer, ProtoChunk> slots = new HashMap<>();
    int x, z, range = 13, radius = 10, lateForgets, outside, chunks, lights;

    /** What the client puts off until the next frame (`ClientLevel.queueLightUpdate`). */
    final java.util.ArrayDeque<Runnable> later = new java.util.ArrayDeque<>();

    /** `ClientLevel.update`, once a frame. */
    void frame() {
        int n = later.size() < 1000 ? Math.max(10, later.size() / 10) : later.size();
        for (; n > 0 && !later.isEmpty(); n--) later.poll().run();
        light.runLightUpdates();
    }

    int slot(int cx, int cz) {
        int n = range * 2 + 1;
        return Math.floorMod(cz, n) * n + Math.floorMod(cx, n);
    }

    boolean inRange(int cx, int cz) {
        return Math.abs(cx - x) <= range && Math.abs(cz - z) <= range;
    }

    ProtoChunk chunk(int cx, int cz) {
        var c = inRange(cx, cz) ? slots.get(slot(cx, cz)) : null;
        return c != null && c.getPos().x() == cx && c.getPos().z() == cz ? c : null;
    }

    @Override
    public LightChunk getChunkForLighting(int cx, int cz) {
        return chunk(cx, cz);
    }

    @Override
    public BlockGetter getLevel() {
        return new BlockGetter() {
            @Override
            public BlockEntity getBlockEntity(BlockPos pos) {
                return null;
            }

            @Override
            public BlockState getBlockState(BlockPos pos) {
                var c = chunk(pos.getX() >> 4, pos.getZ() >> 4);
                return c == null ? Blocks.AIR.defaultBlockState() : c.getBlockState(pos);
            }

            @Override
            public FluidState getFluidState(BlockPos pos) {
                return getBlockState(pos).getFluidState();
            }

            @Override
            public int getHeight() {
                return HEIGHT.getHeight();
            }

            @Override
            public int getMinY() {
                return HEIGHT.getMinY();
            }
        };
    }

    void take(int id, ByteBuf raw) {
        var b = new FriendlyByteBuf(raw);
        switch (id) {
            case 51 -> { // login
                b.skipBytes(5);
                for (int n = b.readVarInt(); n > 0; n--) b.readUtf();
                b.readVarInt();
                view(b.readVarInt());
            }
            case 97 -> {
                x = b.readVarInt();
                z = b.readVarInt();
            }
            case 98 -> view(b.readVarInt());
            case 39 -> {
                long at = b.readLong();
                int cx = (int) at, cz = (int) (at >> 32);
                if (chunk(cx, cz) == null) lateForgets++;
                else {
                    slots.remove(slot(cx, cz));
                    light.setLightEnabled(new ChunkPos(cx, cz), false);
                }
                later.add(() -> {
                    light.setLightEnabled(new ChunkPos(cx, cz), false);
                    for (int y = light.getMinLightSection(); y < light.getMaxLightSection(); y++) {
                        light.queueSectionData(LightLayer.BLOCK, SectionPos.of(cx, y, cz), null);
                        light.queueSectionData(LightLayer.SKY, SectionPos.of(cx, y, cz), null);
                    }
                    for (int y = -4; y <= 19; y++) light.updateSectionStatus(SectionPos.of(cx, y, cz), true);
                });
            }
            case 47 -> {
                int cx = b.readInt(), cz = b.readInt();
                for (int n = b.readVarInt(); n > 0; n--) {
                    b.readVarInt();
                    b.skipBytes(b.readVarInt() * 8);
                }
                int end = b.readVarInt();
                end += b.readerIndex();
                var sections = new LevelChunkSection[24];
                for (int i = 0; i < 24; i++) {
                    sections[i] = new LevelChunkSection(factory);
                    sections[i].read(b);
                }
                if (b.readerIndex() > end) throw new IllegalStateException("sections are longer than said");
                b.readerIndex(end);
                for (int n = b.readVarInt(); n > 0; n--) {
                    b.skipBytes(3);
                    b.readVarInt();
                    b.readNbt();
                }
                if (!inRange(cx, cz)) {
                    outside++;
                    return;
                }
                var c = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, sections, null, null, HEIGHT, factory, null);
                c.initializeLightSources();
                var old = slots.put(slot(cx, cz), c);
                if (old != null && !old.getPos().equals(c.getPos())) light.setLightEnabled(old.getPos(), false);
                chunks++;
                var d = ClientboundLightUpdatePacketData.STREAM_CODEC.decode(b);
                later.add(() -> {
                    light(cx, cz, d);
                    var is = chunk(cx, cz);
                    if (is != null) for (int i = 0; i < 24; i++) light.updateSectionStatus(SectionPos.of(cx, i - 4, cz), is.getSections()[i].hasOnlyAir());
                });
            }
            case 50 -> {
                lights++;
                int cx = b.readVarInt(), cz = b.readVarInt();
                var d = ClientboundLightUpdatePacketData.STREAM_CODEC.decode(b);
                later.add(() -> light(cx, cz, d));
            }
            case 9 -> block(b.readBlockPos(), b.readVarInt());
            case 87 -> {
                var s = SectionPos.of(b.readLong());
                for (int n = b.readVarInt(); n > 0; n--) {
                    long v = b.readVarLong();
                    block(s.relativeToBlockPos((short) (v & 4095)), (int) (v >>> 12));
                }
            }
            default -> { }
        }
    }

    void view(int distance) {
        radius = distance;
        var kept = List.copyOf(slots.values());
        slots.clear();
        range = Math.max(2, distance) + 3;
        for (var c : kept) if (inRange(c.getPos().x(), c.getPos().z())) slots.put(slot(c.getPos().x(), c.getPos().z()), c);
    }

    void light(int cx, int cz, ClientboundLightUpdatePacketData d) {
        sections(cx, cz, LightLayer.SKY, d.skyYMask(), d.emptySkyYMask(), d.skyUpdates().iterator());
        sections(cx, cz, LightLayer.BLOCK, d.blockYMask(), d.emptyBlockYMask(), d.blockUpdates().iterator());
        light.setLightEnabled(new ChunkPos(cx, cz), true);
    }

    void sections(int cx, int cz, LightLayer layer, BitSet mask, BitSet empty, Iterator<byte[]> data) {
        for (int i = 0; i < light.getLightSectionCount(); i++) {
            if (mask.get(i) || empty.get(i)) {
                light.queueSectionData(layer, SectionPos.of(cx, light.getMinLightSection() + i, cz), mask.get(i) ? new DataLayer(data.next().clone()) : new DataLayer());
            }
        }
    }

    /** `LevelChunk.setBlockState`, as far as it is about light. */
    void block(BlockPos pos, int id) {
        var c = chunk(pos.getX() >> 4, pos.getZ() >> 4);
        if (c == null || pos.getY() < -64 || pos.getY() >= 320) return;
        BlockState state = Block.stateById(id);
        var section = c.getSections()[(pos.getY() + 64) >> 4];
        boolean was = section.hasOnlyAir();
        if (was && state.isAir()) return;
        int lx = pos.getX() & 15, ly = pos.getY() & 15, lz = pos.getZ() & 15;
        BlockState old = section.setBlockState(lx, ly, lz, state);
        if (old == state) return;
        if (was != section.hasOnlyAir()) light.updateSectionStatus(SectionPos.of(pos), !was);
        if (LightEngine.hasDifferentLightProperties(old, state)) {
            c.getSkyLightSources().update(c, lx, pos.getY(), lz);
            light.checkBlock(pos);
        }
    }

    static ClientLight read(String folder) throws Exception {
        var c = new ClientLight();
        var files = new ArrayList<Path>();
        try (var l = Files.list(Path.of(folder))) {
            l.filter(p -> p.toString().endsWith(".bin") && p.toString().contains("_play_")).forEach(files::add);
        }
        files.sort(java.util.Comparator.comparingInt(p -> Integer.parseInt(p.getFileName().toString().split("_")[0])));
        // A frame every 16 ms, by when the packets came (FRAME=0: after each of them, as with a client that is never
        // behind: what is wrong then is what it was told).
        long ms = System.getenv("FRAME") == null ? 16 : Long.parseLong(System.getenv("FRAME")), last = 0;
        String was = "";
        BlockPos trace = null;
        if (System.getenv("TRACE") != null) {
            var t = System.getenv("TRACE").split(",");
            trace = new BlockPos(Integer.parseInt(t[0]), Integer.parseInt(t[1]), Integer.parseInt(t[2]));
        }
        for (var p : files) {
            long at = ms == 0 ? last + 1 : Files.getLastModifiedTime(p).toMillis() / ms;
            for (long i = Math.min(at - last, 1000); i > 0; i--) c.frame();
            last = at;
            int id = Integer.parseInt(p.getFileName().toString().split("_")[2].replace(".bin", ""), 16);
            if (id == 51 || id == 97 || id == 98 || id == 39 || id == 47 || id == 50 || id == 9 || id == 87) c.take(id, Unpooled.wrappedBuffer(Files.readAllBytes(p)));
            // TRACE=x,y,z: how the light came about there.
            if (trace != null) {
                var now = c.light.getLayerListener(LightLayer.BLOCK).getLightValue(trace) + " " + c.light.getLayerListener(LightLayer.SKY).getLightValue(trace) + " " + c.getLevel().getBlockState(trace);
                if (!now.equals(was)) System.out.println("  " + p.getFileName() + " (view around " + c.x + " " + c.z + "): block light, sky light, block: " + now);
                was = now;
            }
        }
        while (!c.later.isEmpty()) c.frame();
        c.frame();
        return c;
    }

    boolean drawn(int cx, int cz) {
        if (Math.abs(cx - x) > radius || Math.abs(cz - z) > radius) return false;
        for (int i = 0; i < 9; i++) if (chunk(cx + i % 3 - 1, cz + i / 3 - 1) == null) return false;
        return true;
    }

    public static void main(String[] a) throws Exception {
        var out = System.out;
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HashItems.load();
        factory = PalettedContainerFactory.create(HashItems.ra);
        ClientLight w = read(a[0]), n = read(a[1]);
        int seen = 0, lacking = 0, blocks = 0, sky = 0, lamp = 0, badChunks = 0, shown = 0;
        var pos = new BlockPos.MutableBlockPos();
        for (var c : n.slots.values()) {
            int cx = c.getPos().x(), cz = c.getPos().z();
            if (!n.drawn(cx, cz)) continue;
            seen++;
            var mine = w.chunk(cx, cz);
            if (mine == null || !w.drawn(cx, cz)) {
                lacking++;
                out.println("  the watcher lacks chunk " + cx + " " + cz + " or one beside it");
                continue;
            }
            int before = blocks + sky + lamp;
            for (int y = -65; y <= 320; y++) for (int i = 0; i < 256; i++) {
                pos.set(cx * 16 + (i & 15), y, cz * 16 + (i >> 4));
                boolean in = y >= -64 && y < 320;
                boolean b = in && mine.getBlockState(pos) != c.getBlockState(pos);
                int s0 = w.light.getLayerListener(LightLayer.SKY).getLightValue(pos), s1 = n.light.getLayerListener(LightLayer.SKY).getLightValue(pos);
                int l0 = w.light.getLayerListener(LightLayer.BLOCK).getLightValue(pos), l1 = n.light.getLayerListener(LightLayer.BLOCK).getLightValue(pos);
                if (b) blocks++;
                if (s0 != s1) sky++;
                if (l0 != l1) lamp++;
                if ((b || s0 != s1 || l0 != l1) && shown++ < 6)
                    out.println("  " + pos.toShortString() + ": watcher " + (in ? mine.getBlockState(pos) : "-") + " sky " + s0 + " block " + l0 + ", newcomer " + (in ? c.getBlockState(pos) : "-") + " sky " + s1 + " block " + l1);
            }
            if (blocks + sky + lamp > before) badChunks++;
        }
        out.println("drawn " + seen + " chunks, lacking " + lacking + ", with differences " + badChunks + ": blocks " + blocks + ", sky light " + sky + ", block light " + lamp
            + "  (watcher: " + w.chunks + " chunks sent, " + w.lights + " light updates, " + w.lateForgets + " dropped too late, " + w.outside + " out of range, view " + w.radius + ")");
        System.exit(lacking + blocks + sky + lamp > 0 ? 1 : 0);
    }
}
