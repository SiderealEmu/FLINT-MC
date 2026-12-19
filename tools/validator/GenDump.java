// Prints vanilla world generation values, as ground truth for Flint's worldgen unit tests.
//
//   java -cp <server jar + libraries + .> GenDump <mode> <seed> <out file>
//
// Modes:
//   rng     Xoroshiro / legacy random outputs and positional forks
//   noise   normal-noise values (point path and volume path) for every overworld noise
//   router  every noise-router function at scattered points (uncached point path), and the
//           final density of two chunks sampled as one volume with caches, like NoiseChunk
//   biomes  the multi-noise biome parameter lists (overworld, nether) in registry order
//   terrain noise biomes, per-block biomes and blocks after the terrain step (noise, surface,
//           aquifers, ore veins, carvers) for a few chunks: GenDump terrain seed out preset cx,cz...
//
// Each output line is "<label> <hex float bits or decimal>", easy to parse from Rust.

import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderGetter;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.densityfunction.*;
import net.minecraft.world.level.levelgen.synth.*;

import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class GenDump {
    static PrintWriter out;

    static String hx(float f) { return Integer.toHexString(Float.floatToRawIntBits(f)); }
    static String hd(double d) { return Long.toHexString(Double.doubleToRawLongBits(d)); }

    // Deterministic scatter of sample points (same formula in the Rust test).
    static int[][] points() {
        int[][] p = new int[200][];
        long s = 12345;
        for (int i = 0; i < p.length; i++) {
            s = s * 6364136223846793005L + 1442695040888963407L;
            int x = (int) (s >> 40) % 20000;
            s = s * 6364136223846793005L + 1442695040888963407L;
            int y = (int) ((s >>> 40) % 384) - 64;
            s = s * 6364136223846793005L + 1442695040888963407L;
            int z = (int) (s >> 40) % 20000;
            p[i] = new int[]{x, y, z};
        }
        return p;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        String mode = args[0];
        long seed = Long.parseLong(args[1]);
        out = new PrintWriter(Files.newBufferedWriter(Path.of(args[2])));
        switch (mode) {
            case "rng" -> rng(seed);
            case "noise" -> noise(Validate.fullRegistries(), seed);
            case "router" -> router(Validate.fullRegistries(), seed, args.length > 3 ? args[3] : "overworld");
            case "biomes" -> biomes(Validate.fullRegistries());
            case "terrain" -> terrain(Validate.fullRegistries(), seed, args[3], Arrays.copyOfRange(args, 4, args.length));
            default -> throw new IllegalArgumentException(mode);
        }
        out.close();
    }

    static void rng(long seed) {
        XoroshiroRandomSource x = new XoroshiroRandomSource(seed);
        for (int i = 0; i < 8; i++) out.println("xlong " + x.nextLong());
        for (int i = 0; i < 8; i++) out.println("xint100 " + x.nextInt(100));
        for (int i = 0; i < 8; i++) out.println("xfloat " + hx(x.nextFloat()));
        for (int i = 0; i < 8; i++) out.println("xdouble " + hd(x.nextDouble()));
        for (int i = 0; i < 4; i++) out.println("xgauss " + hd(x.nextGaussian()));
        PositionalRandomFactory pf = new XoroshiroRandomSource(seed).forkPositional();
        out.println("xhash " + pf.fromHashOf("minecraft:terrain").nextLong());
        out.println("xhash2 " + pf.fromHashOf("octave_-7").nextLong());
        out.println("xat " + pf.at(12, -40, 99999).nextLong());
        out.println("xseed " + pf.fromSeed(77).nextLong());
        LegacyRandomSource l = new LegacyRandomSource(seed);
        for (int i = 0; i < 8; i++) out.println("llong " + l.nextLong());
        for (int i = 0; i < 8; i++) out.println("lint100 " + l.nextInt(100));
        for (int i = 0; i < 8; i++) out.println("ldouble " + hd(l.nextDouble()));
        PositionalRandomFactory lp = new LegacyRandomSource(seed).forkPositional();
        out.println("lhash " + lp.fromHashOf("minecraft:terrain").nextLong());
        out.println("lat " + lp.at(-5, 70, 3).nextLong());
    }

    static void noise(RegistryAccess ra, long seed) {
        HolderGetter<NormalNoise> noises = ra.lookupOrThrow(Registries.NOISE);
        PositionalRandomFactory pf = new XoroshiroRandomSource(seed).forkPositional();
        int[][] pts = points();
        var keys = new ArrayList<ResourceKey<NormalNoise>>();
        ra.lookupOrThrow(Registries.NOISE).listElementIds().forEach(keys::add);
        keys.sort(Comparator.comparing(k -> k.identifier().toString()));
        DensityVolume vol = new DensityVolume(3, 5, 2, -17, -64, 40, 4, 8, 4);
        for (var key : keys) {
            String id = key.identifier().toString();
            Noise n = Noises.instantiate(noises, pf, key);
            for (int[] p : pts) {
                out.println("noise " + id + " " + hx(n.get(p[0] * 0.25, p[1] * 0.5, p[2] * 0.25)));
            }
            DensityBuffer b = DensityBuffer.createUnpooled(vol.size());
            n.addToVolume(b, vol, 0.25, 0.125, 1.0F);
            for (int i = 0; i < vol.size(); i++) out.println("vol " + id + " " + hx(b.get(i)));
        }
    }

    static void router(RegistryAccess ra, long seed, String preset) {
        HolderGetter<NormalNoise> noises = ra.lookupOrThrow(Registries.NOISE);
        NoiseGeneratorSettings settings = ra.lookupOrThrow(Registries.NOISE_SETTINGS)
            .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(preset))).value();
        RandomState rs = RandomState.createForTesting(noises, seed, settings);
        NoiseRouter r = settings.noiseRouter();
        DensityFunction[] fns = {r.temperature(), r.vegetation(), r.continents(), r.erosion(), r.depth(), r.ridges(), r.chunkSurfaceLevel(), r.finalDensity()};
        String[] names = {"temperature", "vegetation", "continents", "erosion", "depth", "ridges", "chunk_surface_level", "final_density"};
        int[][] pts = points();
        for (int f = 0; f < fns.length; f++) {
            for (int[] p : pts) {
                out.println("pt " + names[f] + " " + hx(rs.sampleBlockValueUncached(fns[f], p[0], p[1], p[2])));
            }
        }
        int minY = settings.noiseSettings().minY(), h = settings.noiseSettings().height();
        int[][] chunks = {{0, 0}, {-37, 112}};
        for (int[] c : chunks) {
            SamplerContext ctx = SamplerContext.builder().enableCaches().build();
            DensityVolume vol = new DensityVolume(16, h, 16, c[0] * 16, minY, c[1] * 16);
            DensityBuffer b = DensityBuffer.createUnpooled(vol.size());
            rs.getSampler(r.finalDensity()).sampleVolume(ctx, b, vol);
            StringBuilder sb = new StringBuilder("chunk " + c[0] + " " + c[1]);
            for (int i = 0; i < vol.size(); i++) sb.append(' ').append(hx(b.get(i)));
            out.println(sb);
            // Points of the router after the volume, through the same caching context.
            for (int f = 0; f < 6; f++) {
                for (int i = 0; i < 16; i++) {
                    int x = c[0] * 16 + i, z = c[1] * 16 + 15 - i, y = 60 + i * 3;
                    out.println("cpt " + names[f] + " " + hx(rs.getSampler(fns[f]).sampleValue(ctx, x, y, z)));
                }
            }
        }
    }

    static void biomes(RegistryAccess ra) {
        var lists = ra.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST);
        for (String preset : new String[]{"overworld", "nether"}) {
            var list = lists.getOrThrow(ResourceKey.create(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, Identifier.withDefaultNamespace(preset)))
                .value().parameters();
            for (var pair : list.values()) {
                var p = pair.getFirst();
                StringBuilder sb = new StringBuilder("p " + preset + " " + pair.getSecond().getRegisteredName().replace("minecraft:", ""));
                for (var q : new net.minecraft.world.level.biome.Climate.Parameter[]{p.temperature(), p.humidity(), p.continentalness(), p.erosion(), p.depth(), p.weirdness()}) {
                    sb.append(' ').append(q.min()).append(' ').append(q.max());
                }
                sb.append(' ').append(p.offset());
                out.println(sb);
            }
        }
    }

    static void terrain(RegistryAccess ra, long seed, String preset, String[] chunkArgs) throws Exception {
        var settingsHolder = ra.lookupOrThrow(Registries.NOISE_SETTINGS)
            .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(preset)));
        NoiseGeneratorSettings settings = settingsHolder.value();
        net.minecraft.world.level.biome.BiomeSource source;
        if (preset.equals("end")) {
            source = net.minecraft.world.level.biome.TheEndBiomeSource.create(ra.lookupOrThrow(Registries.BIOME));
        } else {
            source = net.minecraft.world.level.biome.MultiNoiseBiomeSource.createFromPreset(ra.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(ResourceKey.create(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, Identifier.withDefaultNamespace(preset))));
        }
        NoiseBasedChunkGenerator gen = new NoiseBasedChunkGenerator(source, settingsHolder);
        // The dimension's build height (the Nether and End build up to 256, above their noise).
        var height = preset.equals("nether") || preset.equals("end")
            ? net.minecraft.world.level.LevelHeightAccessor.create(0, 256)
            : net.minecraft.world.level.LevelHeightAccessor.create(-64, 384);
        var factory = net.minecraft.world.level.chunk.PalettedContainerFactory.create(ra);
        RandomState rs = RandomState.createForGenerator(ra.lookupOrThrow(Registries.NOISE), seed, gen, height);
        var blender = net.minecraft.world.level.levelgen.blending.Blender.empty();
        var createNoiseChunk = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk", RandomState.class, DensityVolume.class, net.minecraft.util.context.ContextMap.class);
        createNoiseChunk.setAccessible(true);
        var carvingMask = java.util.Arrays.stream(NoiseBasedChunkGenerator.class.getDeclaredMethods()).filter(m -> m.getName().equals("generateCarvingMask")).findFirst().orElseThrow();
        carvingMask.setAccessible(true);
        Map<Long, net.minecraft.world.level.chunk.ProtoChunk> noiseChunks = new HashMap<>();
        java.util.function.BiFunction<Integer, Integer, net.minecraft.world.level.chunk.ProtoChunk> noiseBiomes = (x, z) ->
            noiseChunks.computeIfAbsent(net.minecraft.world.level.ChunkPos.pack(x, z), k -> {
                var pc = new net.minecraft.world.level.chunk.ProtoChunk(new net.minecraft.world.level.ChunkPos(x, z),
                    net.minecraft.world.level.chunk.UpgradeData.EMPTY, height, factory, null);
                gen.createNoiseBiomes(rs, blender, pc, factory).join();
                return pc;
            });
        Map<String, Integer> palette = new LinkedHashMap<>();
        for (String c : chunkArgs) {
            String[] xz = c.split(",");
            int cx = Integer.parseInt(xz[0]), cz = Integer.parseInt(xz[1]);
            var chunk = noiseBiomes.apply(cx, cz);
            for (int dx = -1; dx <= 1; dx++) for (int dz = -1; dz <= 1; dz++) noiseBiomes.apply(cx + dx, cz + dz);
            net.minecraft.world.level.biome.NoiseBiomeResolver resolver = (qx, qy, qz) ->
                noiseChunks.get(net.minecraft.world.level.ChunkPos.pack(qx >> 2, qz >> 2)).getNoiseBiomeChunk().getNoiseBiome(qx, qy, qz);
            // noise biomes of the chunk itself
            StringBuilder nb = new StringBuilder("noise " + cx + " " + cz);
            for (int qy = height.getMinY() >> 2; qy < (height.getMinY() + height.getHeight()) >> 2; qy++)
                for (int qz = 0; qz < 4; qz++) for (int qx = 0; qx < 4; qx++)
                    nb.append(' ').append(resolver.getNoiseBiome(cx * 4 + qx, qy, cz * 4 + qz).getRegisteredName().replace("minecraft:", ""));
            out.println(nb);
            gen.createBiomes(resolver, rs, chunk).join();
            chunk.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES);
            var possible = chunk.collectBiomesInPalette(new HashSet<>());
            // terrain, as NoiseBasedChunkGenerator.buildTerrain does without structures
            var ns = settings.noiseSettings().clampToHeightAccessor(height);
            DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
            try (NoiseChunk noiseChunk = (NoiseChunk) createNoiseChunk.invoke(gen, rs, volume, net.minecraft.util.context.ContextMap.EMPTY)) {
                var climate = settings.noiseRouter().createClimateSampler(noiseChunk.cachingSamplers());
                var biomeResolver = source.createResolver(climate);
                var mask = carvingMask.invoke(gen, chunk, blender, rs, null, biomeResolver, height, rs.verticalAnchors());
                var builder = new ChunkTerrainBuilder(rs, noiseChunk.cachingSamplers(), noiseChunk.volumeWithBlocks(), settings.materialRule().value(), chunk, possible);
                builder.fillChunk(chunk, noiseChunk, (net.minecraft.world.level.chunk.CarvingMask) mask);
            }
            StringBuilder bb = new StringBuilder("blocks " + cx + " " + cz);
            StringBuilder bi = new StringBuilder("biomes " + cx + " " + cz);
            var pos = new net.minecraft.core.BlockPos.MutableBlockPos();
            for (int y = height.getMinY(); y < height.getMinY() + height.getHeight(); y++)
                for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) {
                    pos.set(cx * 16 + x, y, cz * 16 + z);
                    String st = net.minecraft.commands.arguments.blocks.BlockStateParser.serialize(chunk.getBlockState(pos)).replace("minecraft:", "");
                    Integer id = palette.get(st);
                    if (id == null) { id = palette.size(); palette.put(st, id); out.println("pal " + id + " " + st); }
                    bb.append(' ').append(id);
                    bi.append(' ').append(chunk.getBiome(pos.getX(), y, pos.getZ()).getRegisteredName().replace("minecraft:", ""));
                }
            out.println(bb);
            out.println(bi);
            StringBuilder pp = new StringBuilder("post " + cx + " " + cz);
            var post = chunk.getPostProcessing();
            for (int i = 0; i < post.length; i++) if (post[i] != null) for (short s : post[i].toShortArray()) pp.append(' ').append(i).append(':').append(s);
            out.println(pp);
        }
    }
}
