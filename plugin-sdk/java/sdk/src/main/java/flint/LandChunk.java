package flint;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiConsumer;

/**
 * A chunk of a world whose land the plugin makes (a {@link NewWorld} whose ground is an {@link OwnLand}).
 * Blocks go by their place in the world; what lies in another chunk is left out, so a tower at the edge can
 * be built by each of the chunks it stands in, whole.
 *
 * <pre>{@code
 * @Override
 * public ChunkOutcome makeChunk(WantedChunk wanted) {
 *     var chunk = new LandChunk(wanted);
 *     var hills = new Noise(chunk.seed(), 4);
 *     chunk.columns((x, z) -> chunk.fill(x, z, chunk.minY(), 70 + (int) (hills.at(x / 200.0, z / 200.0) * 40), "stone"));
 *     chunk.dress();
 *     return chunk.made();
 * }
 * }</pre>
 */
public final class LandChunk {
    private static final String AIR = "minecraft:air";

    private final WantedChunk wanted;
    private final List<String> palette = new ArrayList<>(List.of(AIR));
    private final Map<String, Integer> places = new HashMap<>(Map.of(AIR, 0, "air", 0));
    /** Of the whole height, once there is one that is not air. (What grows bit by bit is copied each time.) */
    private int[] blocks = new int[0];
    /** How many of them count: up to the highest layer with something in it. */
    private int used;
    private final List<Pair<Integer, String>> contents = new ArrayList<>();
    private byte[] biomes = new byte[0];
    private boolean dressed;

    public LandChunk(WantedChunk wanted) {
        this.wanted = wanted;
    }

    /** What {@link Events#makeChunk} answers. */
    public ChunkOutcome made() {
        return ChunkOutcome.made(new MadeChunk(used == blocks.length ? blocks : Arrays.copyOf(blocks, used), biomes).withPalette(palette).withContents(contents).withDressed(dressed));
    }

    /** The id of the world it is for: {@code mazes:hedge}. */
    public String world() {
        return wanted.world();
    }

    /** Which land: what the plugin gave with the world. */
    public String land() {
        return wanted.land();
    }

    public long seed() {
        return wanted.seed();
    }

    /** Which chunk: its blocks begin at 16 times this. */
    public int x() {
        return wanted.x();
    }

    public int z() {
        return wanted.z();
    }

    /** The lowest y there is. */
    public int minY() {
        return wanted.minY();
    }

    public int height() {
        return wanted.height();
    }

    /** All its 256 columns, by their x and z in the world. */
    public void columns(BiConsumer<Integer, Integer> each) {
        for (int i = 0; i < 256; i++) each.accept(x() * 16 + (i & 15), z() * 16 + (i >> 4));
    }

    /**
     * Dice for this chunk, which fall the same way whenever it is made. Another {@code salt} for other
     * things, so that one more tree does not move the treasure.
     */
    public Dice dice(int salt) {
        return new Dice(seed(), x(), z(), salt);
    }

    private int kind(String block) {
        Integer known = places.get(block);
        if (known != null) return known;
        palette.add(block);
        places.put(block, palette.size() - 1);
        return palette.size() - 1;
    }

    /** Where a block is in {@code blocks}, or -1: in another chunk. */
    private int place(int x, int y, int z) {
        int layer = y - minY();
        if (x >> 4 != x() || z >> 4 != z() || layer < 0 || layer >= height()) return -1;
        return layer * 256 + (z & 15) * 16 + (x & 15);
    }

    /** Room for the blocks of so many layers. */
    private void upTo(int layers) {
        if (blocks.length == 0) blocks = new int[height() * 256];
        used = Math.max(used, layers * 256);
    }

    /** A block somewhere in the world, as {@link Server#setBlock} takes it ({@code oak_stairs[facing=east]}). */
    public void set(int x, int y, int z, String block) {
        int at = place(x, y, z);
        if (at < 0) return;
        int kind = kind(block);
        if (kind != 0) upTo(at / 256 + 1);
        if (at < used) blocks[at] = kind;
    }

    /** Fills a column, from one y to another, both included. */
    public void fill(int x, int z, int from, int to, String block) {
        int low = Math.max(Math.min(from, to), minY()), high = Math.min(Math.max(from, to), minY() + height() - 1);
        int at = place(x, low, z);
        if (low > high || at < 0) return;
        int kind = kind(block);
        if (kind != 0) upTo(high - minY() + 1);
        for (int end = Math.min(at + (high - low) * 256 + 1, used); at < end; at += 256) blocks[at] = kind;
    }

    /** Fills all from one corner to the other, both included. */
    public void fillBox(int x1, int y1, int z1, int x2, int y2, int z2, String block) {
        int left = Math.max(Math.min(x1, x2), x() * 16), right = Math.min(Math.max(x1, x2), x() * 16 + 15);
        int low = Math.max(Math.min(y1, y2), minY()), high = Math.min(Math.max(y1, y2), minY() + height() - 1);
        int back = Math.max(Math.min(z1, z2), z() * 16), front = Math.min(Math.max(z1, z2), z() * 16 + 15);
        if (left > right || low > high || back > front) return;
        int kind = kind(block);
        if (kind != 0) upTo(high - minY() + 1);
        for (int y = low; y <= high; y++) {
            for (int z = back; z <= front; z++) {
                int at = place(left, y, z);
                if (at < used) Arrays.fill(blocks, at, at + right - left + 1, kind);
            }
        }
    }

    /** What was put there; null: it is in another chunk. */
    public String get(int x, int y, int z) {
        int at = place(x, y, z);
        return at < 0 ? null : at < used ? palette.get(blocks[at]) : AIR;
    }

    /** The highest block of a column that is not air; null: there is none, or it is in another chunk. */
    public Integer top(int x, int z) {
        int column = place(x, minY(), z);
        for (int layer = used / 256 - 1; layer >= 0 && column >= 0; layer--) {
            if (blocks[layer * 256 + column] != 0) return minY() + layer;
        }
        return null;
    }

    /**
     * What is in a block that was put there, or written on it, as {@code /data} shows it:
     * {@code {LootTable:"minecraft:chests/simple_dungeon"}}.
     */
    public void setContents(int x, int y, int z, String data) {
        int at = place(x, y, z);
        if (at >= 0 && at < used) contents.add(new Pair<>(at, data));
    }

    private static int cell(int x, int z) {
        return ((z & 15) >> 2) * 4 + ((x & 15) >> 2);
    }

    /**
     * The biome of a column, by its place in the list the plugin gave with the world. (Each four by four
     * columns have one: what is said last counts.)
     */
    public void setBiome(int x, int z, int biome) {
        if (place(x, minY(), z) < 0) return;
        if (biomes.length == 0) biomes = new byte[16];
        for (int at = cell(x, z); at < biomes.length; at += 16) biomes[at] = (byte) biome;
    }

    /** The biome at one height, as in a cave. (Each four by four by four blocks have one.) */
    public void setBiome(int x, int y, int z, int biome) {
        if (place(x, y, z) < 0) return;
        if (biomes.length <= 16) {
            byte[] column = Arrays.copyOf(biomes, 16);
            biomes = new byte[height() / 4 * 16];
            for (int at = 0; at < biomes.length; at++) biomes[at] = column[at % 16];
        }
        biomes[(y - minY()) / 4 * 16 + cell(x, z)] = (byte) biome;
    }

    /**
     * Has the game put the ground on the {@code stone} that belongs to the biome: grass and earth, sand,
     * snow, deepslate and bedrock far below. Everything that is not stone stays as it is.
     */
    public void dress() {
        dressed = true;
    }
}
