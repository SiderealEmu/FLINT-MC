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
//   features blocks of the 3x3 chunks around each center after decorating the 5x5 around it
//           (no structures): GenDump features seed out preset cx,cz...
//   structures the same with structures: starts, references, terrain shaped by structures
//           (beardifier), structure pieces placed during decoration. "beard cx cz" marks
//           chunks of the 7x7 whose terrain a structure shaped. GenDump structures seed out preset cx,cz...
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
            case "features" -> features(Validate.fullRegistries(), seed, args[3], Arrays.copyOfRange(args, 4, args.length));
            case "structures" -> structures(Validate.fullRegistries(), seed, args[3], Arrays.copyOfRange(args, 4, args.length));
            case "heights" -> heights(Validate.fullRegistries(), seed, args[3], Arrays.copyOfRange(args, 4, args.length));
            case "transforms" -> transforms(args[3]);
            case "rings" -> rings(Validate.fullRegistries(), seed, args[3]);
            case "starts" -> starts(Validate.fullRegistries(), seed, args[3], Integer.parseInt(args[4]), Integer.parseInt(args[5]), Integer.parseInt(args[6]), Integer.parseInt(args[7]));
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

    // Builds chunks up to the terrain step (biomes, noise, surface, aquifers, ore veins, carvers),
    // exactly as NoiseBasedChunkGenerator does without structures.
    static class Terrain {
        final RegistryAccess ra;
        final NoiseGeneratorSettings settings;
        final net.minecraft.world.level.biome.BiomeSource source;
        final NoiseBasedChunkGenerator gen;
        final net.minecraft.world.level.LevelHeightAccessor height;
        final net.minecraft.world.level.chunk.PalettedContainerFactory factory;
        final RandomState rs;
        final net.minecraft.world.level.levelgen.blending.Blender blender = net.minecraft.world.level.levelgen.blending.Blender.empty();
        final java.lang.reflect.Method createNoiseChunk, carvingMask;
        final Map<Long, net.minecraft.world.level.chunk.ProtoChunk> noiseChunks = new HashMap<>();
        final Map<Long, net.minecraft.world.level.chunk.ProtoChunk> built = new HashMap<>();
        // Set by the structures mode: the beardifier for a chunk's terrain (null: none).
        java.util.function.Function<net.minecraft.world.level.chunk.ProtoChunk, net.minecraft.util.context.ContextMap> samplerFields;
        final net.minecraft.world.level.dimension.DimensionType dimType;
        final ResourceKey<net.minecraft.world.level.Level> dim;

        // preset: noise settings by name with vanilla's biomes, or a dimension by its whole id
        // ("minecraft:overworld", "pack:sky") as the packs of VALIDATE_PACKS make it.
        Terrain(RegistryAccess ra, long seed, String preset) throws Exception {
            this.ra = ra;
            if (preset.contains(":")) {
                dim = ResourceKey.create(Registries.DIMENSION, Identifier.parse(preset));
                var key = Registries.levelToLevelStem(dim);
                var stem = Validate.DIMENSIONS.lookup(Registries.LEVEL_STEM).flatMap(r -> r.getOptional(key))
                    .orElseGet(() -> net.minecraft.world.level.levelgen.presets.WorldPresets.createNormalWorldDimensions(ra).dimensions().get(key));
                gen = (NoiseBasedChunkGenerator) stem.generator();
                settings = gen.generatorSettings().value();
                source = gen.getBiomeSource();
                dimType = stem.type().value();
                height = net.minecraft.world.level.LevelHeightAccessor.create(dimType.minY(), dimType.height());
            } else {
            var dimKey = preset.equals("nether") ? net.minecraft.world.level.dimension.BuiltinDimensionTypes.NETHER
                : preset.equals("end") ? net.minecraft.world.level.dimension.BuiltinDimensionTypes.END
                : net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD;
            dimType = ra.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(dimKey).value();
            dim = preset.equals("nether") ? net.minecraft.world.level.Level.NETHER : preset.equals("end") ? net.minecraft.world.level.Level.END : net.minecraft.world.level.Level.OVERWORLD;
            var settingsHolder = ra.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.withDefaultNamespace(preset)));
            settings = settingsHolder.value();
            if (preset.equals("end")) {
                source = net.minecraft.world.level.biome.TheEndBiomeSource.create(ra.lookupOrThrow(Registries.BIOME));
            } else {
                source = net.minecraft.world.level.biome.MultiNoiseBiomeSource.createFromPreset(ra.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(ResourceKey.create(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, Identifier.withDefaultNamespace(preset.equals("nether") ? preset : "overworld"))));
            }
            // (Amplified land and large biomes: the overworld's biomes with settings of their own.)
            gen = new NoiseBasedChunkGenerator(source, settingsHolder);
            // The dimension's build height (the Nether and End build up to 256, above their noise).
            height = preset.equals("nether") || preset.equals("end")
                ? net.minecraft.world.level.LevelHeightAccessor.create(0, 256)
                : net.minecraft.world.level.LevelHeightAccessor.create(-64, 384);
            }
            factory = net.minecraft.world.level.chunk.PalettedContainerFactory.create(ra);
            rs = RandomState.createForGenerator(ra.lookupOrThrow(Registries.NOISE), seed, gen, height);
            createNoiseChunk = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk", RandomState.class, DensityVolume.class, net.minecraft.util.context.ContextMap.class);
            createNoiseChunk.setAccessible(true);
            carvingMask = java.util.Arrays.stream(NoiseBasedChunkGenerator.class.getDeclaredMethods()).filter(m -> m.getName().equals("generateCarvingMask")).findFirst().orElseThrow();
            carvingMask.setAccessible(true);
        }

        net.minecraft.world.level.chunk.ProtoChunk noiseBiomes(int x, int z) {
            return noiseChunks.computeIfAbsent(net.minecraft.world.level.ChunkPos.pack(x, z), k -> {
                var pc = new net.minecraft.world.level.chunk.ProtoChunk(new net.minecraft.world.level.ChunkPos(x, z),
                    net.minecraft.world.level.chunk.UpgradeData.EMPTY, height, factory, null);
                gen.createNoiseBiomes(rs, blender, pc, factory).join();
                return pc;
            });
        }

        net.minecraft.world.level.biome.NoiseBiomeResolver resolver() {
            return (qx, qy, qz) -> noiseChunks.get(net.minecraft.world.level.ChunkPos.pack(qx >> 2, qz >> 2)).getNoiseBiomeChunk().getNoiseBiome(qx, qy, qz);
        }

        String noiseLine(int cx, int cz) {
            var resolver = resolver();
            StringBuilder nb = new StringBuilder("noise " + cx + " " + cz);
            for (int qy = height.getMinY() >> 2; qy < (height.getMinY() + height.getHeight()) >> 2; qy++)
                for (int qz = 0; qz < 4; qz++) for (int qx = 0; qx < 4; qx++)
                    nb.append(' ').append(resolver.getNoiseBiome(cx * 4 + qx, qy, cz * 4 + qz).getRegisteredName().replace("minecraft:", ""));
            return nb.toString();
        }

        net.minecraft.world.level.chunk.ProtoChunk chunk(int cx, int cz) throws Exception {
            var done = built.get(net.minecraft.world.level.ChunkPos.pack(cx, cz));
            if (done != null) return done;
            var chunk = noiseBiomes(cx, cz);
            for (int dx = -1; dx <= 1; dx++) for (int dz = -1; dz <= 1; dz++) noiseBiomes(cx + dx, cz + dz);
            var resolver = resolver();
            gen.createBiomes(resolver, rs, chunk).join();
            chunk.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES);
            var possible = chunk.collectBiomesInPalette(new HashSet<>());
            var ns = settings.noiseSettings().clampToHeightAccessor(height);
            DensityVolume volume = new DensityVolume(16, ns.height(), 16, cx * 16, ns.minY(), cz * 16);
            var fields = samplerFields == null ? net.minecraft.util.context.ContextMap.EMPTY : samplerFields.apply(chunk);
            try (NoiseChunk noiseChunk = (NoiseChunk) createNoiseChunk.invoke(gen, rs, volume, fields)) {
                var climate = settings.noiseRouter().createClimateSampler(noiseChunk.cachingSamplers());
                var biomeResolver = source.createResolver(climate);
                var mask = carvingMask.invoke(gen, chunk, blender, rs, null, biomeResolver, height, rs.verticalAnchors());
                var builder = new ChunkTerrainBuilder(rs, noiseChunk.cachingSamplers(), noiseChunk.volumeWithBlocks(), settings.materialRule().value(), chunk, possible);
                builder.fillChunk(chunk, noiseChunk, (net.minecraft.world.level.chunk.CarvingMask) mask);
            }
            built.put(net.minecraft.world.level.ChunkPos.pack(cx, cz), chunk);
            return chunk;
        }
    }

    static final Map<String, Integer> palette = new LinkedHashMap<>();

    // "blocks", "biomes" and "post" lines of a chunk.
    static void dumpChunk(net.minecraft.world.level.chunk.ChunkAccess chunk, net.minecraft.world.level.LevelHeightAccessor height) {
        int cx = chunk.getPos().x(), cz = chunk.getPos().z();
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

    static void terrain(RegistryAccess ra, long seed, String preset, String[] chunkArgs) throws Exception {
        Terrain t = new Terrain(ra, seed, preset);
        for (String c : chunkArgs) {
            String[] xz = c.split(",");
            int cx = Integer.parseInt(xz[0]), cz = Integer.parseInt(xz[1]);
            for (int dx = -1; dx <= 1; dx++) for (int dz = -1; dz <= 1; dz++) t.noiseBiomes(cx + dx, cz + dz);
            out.println(t.noiseLine(cx, cz));
            dumpChunk(t.chunk(cx, cz), t.height);
        }
    }


    // Column heights from the noise alone (what structures use before terrain exists):
    // GenDump heights seed out preset x,z... prints "h x z world_surface_wg ocean_floor_wg".
    static void heights(RegistryAccess ra, long seed, String preset, String[] points) throws Exception {
        Terrain t = new Terrain(ra, seed, preset);
        for (String p : points) {
            String[] xz = p.split(",");
            int x = Integer.parseInt(xz[0]), z = Integer.parseInt(xz[1]);
            int ws = t.gen.getFirstFreeHeight(x, z, Heightmap.Types.WORLD_SURFACE_WG, t.height, t.rs);
            int of = t.gen.getFirstFreeHeight(x, z, Heightmap.Types.OCEAN_FLOOR_WG, t.height, t.rs);
            out.println("h " + x + " " + z + " " + ws + " " + of);
        }
    }

    // BlockState.rotate / mirror for every state: 5 little-endian u16 arrays of (result - state) (rotations
    // clockwise_90, 180, counterclockwise_90; mirrors left_right, front_back), raw deflated.
    static void transforms(String file) throws Exception {
        var reg = net.minecraft.world.level.block.Block.BLOCK_STATE_REGISTRY;
        int n = reg.size();
        var buf = java.nio.ByteBuffer.allocate(n * 10 + 4).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        buf.putInt(n);
        var rots = new net.minecraft.world.level.block.Rotation[]{net.minecraft.world.level.block.Rotation.CLOCKWISE_90, net.minecraft.world.level.block.Rotation.CLOCKWISE_180, net.minecraft.world.level.block.Rotation.COUNTERCLOCKWISE_90};
        var mirs = new net.minecraft.world.level.block.Mirror[]{net.minecraft.world.level.block.Mirror.LEFT_RIGHT, net.minecraft.world.level.block.Mirror.FRONT_BACK};
        int changed = 0;
        for (var r : rots) for (int i = 0; i < n; i++) { int j = reg.getId(reg.byId(i).rotate(r)); if (j != i) changed++; buf.putShort((short) (j - i)); }
        for (var m : mirs) for (int i = 0; i < n; i++) { int j = reg.getId(reg.byId(i).mirror(m)); if (j != i) changed++; buf.putShort((short) (j - i)); }
        var def = new java.util.zip.Deflater(9, true);
        def.setInput(buf.array());
        def.finish();
        var o = new java.io.ByteArrayOutputStream();
        byte[] tmp = new byte[65536];
        while (!def.finished()) { int k = def.deflate(tmp); o.write(tmp, 0, k); }
        Files.write(Path.of(file), o.toByteArray());
        out.println("states " + n + " changed " + changed + " bytes " + o.size());
    }

    // Concentric ring positions (strongholds): "ring <set> cx cz" in vanilla's order.
    static void rings(RegistryAccess ra, long seed, String preset) throws Exception {
        Terrain t = new Terrain(ra, seed, preset);
        var state = t.gen.createState(ra.lookupOrThrow(Registries.STRUCTURE_SET), t.rs, seed);
        state.ensureStructuresGenerated();
        for (var set : state.possibleStructureSets()) {
            if (set.value().placement() instanceof net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement p) {
                for (var pos : state.getRingPositionsFor(p)) out.println("ring " + set.unwrapKey().get().identifier() + " " + pos.x() + " " + pos.z());
            }
        }
    }

    // Structure starts of every chunk in [cx0,cx1] x [cz0,cz1], as vanilla saves them:
    // "start cx cz id <base64 NBT of StructureStart.createTag>". GenDump starts seed out preset cx0 cz0 cx1 cz1
    static void starts(RegistryAccess ra, long seed, String preset, int cx0, int cz0, int cx1, int cz1) throws Exception {
        Terrain t = new Terrain(ra, seed, preset);
        var state = t.gen.createState(ra.lookupOrThrow(Registries.STRUCTURE_SET), t.rs, seed);
        state.ensureStructuresGenerated();
        var tmp = java.nio.file.Files.createTempDirectory("gendump");
        var access = net.minecraft.world.level.storage.LevelStorageSource.createDefault(tmp).createAccess("gd");
        var templates = new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager(Validate.RM, access, net.minecraft.util.datafix.DataFixers.getDataFixer(), ra.lookupOrThrow(Registries.BLOCK));
        var ctx = new net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext(ra, templates);
        var dim = t.dim;
        var climate = t.rs.createClimateSampler(net.minecraft.world.level.levelgen.densityfunction.SamplerContext.builder().enableCaches().build());
        var structures = ra.lookupOrThrow(Registries.STRUCTURE);
        for (var set : state.possibleStructureSets()) out.println("set " + set.unwrapKey().get().identifier());
        // GENDUMP_SET=minecraft:x: only that structure set (for scanning large areas)
        String only = System.getenv("GENDUMP_SET");
        if (only != null) out.println("only " + only);
        for (int cx = cx0; cx <= cx1; cx++) for (int cz = cz0; cz <= cz1; cz++) {
            var pos = new net.minecraft.world.level.ChunkPos(cx, cz);
            for (var set : state.possibleStructureSets()) {
                if (only != null && !set.unwrapKey().get().identifier().toString().equals(only)) continue;
                if (!set.value().placement().isStructureChunk(state, cx, cz)) continue;
                var start = set.value().tryGenerateStartInChunk(t.gen, ra, state, pos, t.height, templates, dim, climate);
                String setId = set.unwrapKey().get().identifier().toString();
                if (start == null) { out.println("none " + cx + " " + cz + " " + setId); continue; }
                var tag = start.createTag(ctx, pos);
                var bytes = new java.io.ByteArrayOutputStream();
                net.minecraft.nbt.NbtIo.write(tag, new java.io.DataOutputStream(bytes));
                out.println("start " + cx + " " + cz + " " + structures.getKey(start.getStructure()) + " " + java.util.Base64.getEncoder().encodeToString(bytes.toByteArray()));
            }
        }
    }

    // Decorates the 5x5 chunks around each given center (row by row, west to east), on 7x7
    // terrain chunks, through a WorldGenLevel that behaves like WorldGenRegion, and prints the
    // center 3x3 afterwards. Structures are off. GenDump features seed out preset cx,cz...
    static void features(RegistryAccess ra, long seed, String preset, String[] chunkArgs) throws Exception {
        Terrain t = new Terrain(ra, seed, preset);
        var dimType = t.dimType;
        var heights = java.util.EnumSet.of(Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.WORLD_SURFACE);
        var options = new WorldOptions(seed, false, false);
        for (String c : chunkArgs) {
            String[] xz = c.split(",");
            int cx = Integer.parseInt(xz[0]), cz = Integer.parseInt(xz[1]);
            for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++) {
                var ch = t.chunk(cx + dx, cz + dz);
                if (ch.getPersistedStatus() == net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES) {
                    Heightmap.primeHeightmaps(ch, heights);
                    Heightmap.copyHeightmap(ch, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
                    Heightmap.copyHeightmap(ch, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                    ch.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.TERRAIN);
                }
            }
            // noise biomes of the 7x7 (exact climate ties: vanilla's pick depends on its thread)
            for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++)
                if (t.noiseBiomes(cx + dx, cz + dz).getNoiseBiomeChunk() != null) out.println(t.noiseLine(cx + dx, cz + dz));
            for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) {
                var ch = t.chunk(cx + dx, cz + dz);
                if (ch.getPersistedStatus() != net.minecraft.world.level.chunk.status.ChunkStatus.TERRAIN) continue;
                ch.setNoiseBiomeChunk(null);
                var level = Region.create(t, dimType, seed, ch);
                var sm = new net.minecraft.world.level.StructureManager(level, options, null);
                String[] rng = System.getenv("GENDUMP_RNG") == null ? null : System.getenv("GENDUMP_RNG").split(",");
                if (rng != null && Integer.parseInt(rng[1]) == cx + dx && Integer.parseInt(rng[2]) == cz + dz) decorateTraced(t, level, ch, rng[0]);
                else t.gen.applyBiomeDecoration(level, ch, sm);
                ch.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.FEATURES);
            }
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) dumpChunk(t.chunk(cx + dx, cz + dz), t.height);
        }
    }

    // Like features, with structures: starts for every chunk within 11 of the center (the 7x7
    // terrain chunks read references, which read starts 8 chunks away), references, terrain
    // with the beardifier, then decoration with structure pieces.
    static void structures(RegistryAccess ra, long seed, String preset, String[] chunkArgs) throws Exception {
        Region.noEntities = System.getenv("GENDUMP_NO_ENTITIES") != null;
        Terrain t = new Terrain(ra, seed, preset);
        var dimType = t.dimType;
        var dim = t.dim;
        var heights = java.util.EnumSet.of(Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.WORLD_SURFACE);
        var options = new WorldOptions(seed, true, false);
        var state = t.gen.createState(ra.lookupOrThrow(Registries.STRUCTURE_SET), t.rs, seed);
        state.ensureStructuresGenerated();
        var tmp = java.nio.file.Files.createTempDirectory("gendump");
        var access = net.minecraft.world.level.storage.LevelStorageSource.createDefault(tmp).createAccess("gd");
        var templates = new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager(Validate.RM, access, net.minecraft.util.datafix.DataFixers.getDataFixer(), ra.lookupOrThrow(Registries.BLOCK));
        var plain = new net.minecraft.world.level.StructureManager(null, options, null);
        Set<Long> started = new HashSet<>();
        Set<Long> referenced = new HashSet<>();
        java.util.function.BiConsumer<Integer, Integer> ensureStarts = (x, z) -> {
            if (!started.add(net.minecraft.world.level.ChunkPos.pack(x, z))) return;
            var pc = t.noiseBiomes(x, z);
            t.gen.createStructures(ra, state, plain, pc, templates, dim).join();
        };
        java.util.function.BiConsumer<Integer, Integer> ensureRefs = (x, z) -> {
            if (!referenced.add(net.minecraft.world.level.ChunkPos.pack(x, z))) return;
            for (int sx = x - 8; sx <= x + 8; sx++) for (int sz = z - 8; sz <= z + 8; sz++) ensureStarts.accept(sx, sz);
            var target = t.noiseBiomes(x, z);
            for (int sx = x - 8; sx <= x + 8; sx++) for (int sz = z - 8; sz <= z + 8; sz++) {
                long key = net.minecraft.world.level.ChunkPos.pack(sx, sz);
                for (var start : t.noiseBiomes(sx, sz).getAllStarts().values())
                    if (start.getBoundingBox().intersects(x * 16, z * 16, x * 16 + 15, z * 16 + 15)) target.addReferenceForStructure(start.getStructure(), key);
            }
        };
        Set<Long> beards = new HashSet<>();
        t.samplerFields = pc -> {
            int x = pc.getPos().x(), z = pc.getPos().z();
            ensureRefs.accept(x, z);
            var level = Region.create(t, dimType, seed, pc);
            var sm = new net.minecraft.world.level.StructureManager(level, options, null);
            // GENDUMP_NO_BEARD: terrain without structure adaptation (checks pieces before the beardifier exists)
            var beard = System.getenv("GENDUMP_NO_BEARD") != null ? net.minecraft.world.level.levelgen.Beardifier.EMPTY
                : net.minecraft.world.level.levelgen.Beardifier.forStructuresInChunk(sm, pc.getPos());
            if (beard != net.minecraft.world.level.levelgen.Beardifier.EMPTY) beards.add(net.minecraft.world.level.ChunkPos.pack(x, z));
            return net.minecraft.util.context.ContextMap.builder().set(net.minecraft.world.level.levelgen.Beardifier.CONTEXT_KEY, beard).build();
        };
        for (String c : chunkArgs) {
            String[] xz = c.split(",");
            int cx = Integer.parseInt(xz[0]), cz = Integer.parseInt(xz[1]);
            for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++) {
                ensureRefs.accept(cx + dx, cz + dz);
                var ch = t.chunk(cx + dx, cz + dz);
                if (ch.getPersistedStatus() == net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES) {
                    Heightmap.primeHeightmaps(ch, heights);
                    Heightmap.copyHeightmap(ch, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
                    Heightmap.copyHeightmap(ch, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                    ch.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.TERRAIN);
                }
            }
            // noise biomes of the 7x7 (exact climate ties: vanilla's pick depends on its thread)
            for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++)
                if (t.noiseBiomes(cx + dx, cz + dz).getNoiseBiomeChunk() != null) out.println(t.noiseLine(cx + dx, cz + dz));
            for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) {
                var ch = t.chunk(cx + dx, cz + dz);
                if (ch.getPersistedStatus() != net.minecraft.world.level.chunk.status.ChunkStatus.TERRAIN) continue;
                ch.setNoiseBiomeChunk(null);
                var level = Region.create(t, dimType, seed, ch);
                var sm = new net.minecraft.world.level.StructureManager(level, options, null);
                String[] rng = System.getenv("GENDUMP_RNG") == null ? null : System.getenv("GENDUMP_RNG").split(",");
                if (rng != null && Integer.parseInt(rng[1]) == cx + dx && Integer.parseInt(rng[2]) == cz + dz) decorateTraced(t, level, ch, rng[0], sm);
                else t.gen.applyBiomeDecoration(level, ch, sm);
                ch.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.FEATURES);
            }
            for (int dz = -3; dz <= 3; dz++) for (int dx = -3; dx <= 3; dx++)
                if (beards.contains(net.minecraft.world.level.ChunkPos.pack(cx + dx, cz + dz))) out.println("beard " + (cx + dx) + " " + (cz + dz));
            var structures = ra.lookupOrThrow(Registries.STRUCTURE);
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) {
                var ch = t.chunk(cx + dx, cz + dz);
                dumpChunk(ch, t.height);
                // references in iteration order: "refs cx cz structure sx,sz ..."
                for (var e : ch.getAllReferences().entrySet()) {
                    StringBuilder rb = new StringBuilder("refs " + (cx + dx) + " " + (cz + dz) + " " + structures.getKey(e.getKey()));
                    for (long k : e.getValue()) rb.append(' ').append(net.minecraft.world.level.ChunkPos.unpack(k).x()).append(',').append(net.minecraft.world.level.ChunkPos.unpack(k).z());
                    out.println(rb);
                }
            }
        }
    }

    // A WorldgenRandom that prints every bit draw while on.
    static class LoggingRandom extends WorldgenRandom {
        boolean on;
        LoggingRandom(RandomSource r) { super(r); }
        @Override public int next(int bits) { int v = super.next(bits); if (on) System.err.println("RNG " + bits + " " + v); return v; }
    }

    // applyBiomeDecoration's feature loop (structures off) with a LoggingRandom that is on
    // while the named placed feature places.
    @SuppressWarnings("unchecked")
    static void decorateTraced(Terrain t, net.minecraft.world.level.WorldGenLevel level, net.minecraft.world.level.chunk.ChunkAccess chunk, String name) throws Exception {
        decorateTraced(t, level, chunk, name, null);
    }

    static void decorateTraced(Terrain t, net.minecraft.world.level.WorldGenLevel level, net.minecraft.world.level.chunk.ChunkAccess chunk, String name,
            net.minecraft.world.level.StructureManager sm) throws Exception {
        var g = t.gen;
        var fps = net.minecraft.world.level.chunk.ChunkGenerator.class.getDeclaredField("featuresPerStep"); fps.setAccessible(true);
        var gsg = net.minecraft.world.level.chunk.ChunkGenerator.class.getDeclaredField("generationSettingsGetter"); gsg.setAccessible(true);
        var featureList = ((java.util.function.Supplier<List<net.minecraft.world.level.biome.FeatureSorter.StepFeatureData>>) fps.get(g)).get();
        var settings = (java.util.function.Function<Holder<net.minecraft.world.level.biome.Biome>, net.minecraft.world.level.biome.BiomeGenerationSettings>) gsg.get(g);
        var center = chunk.getPos();
        var origin = net.minecraft.core.SectionPos.of(center, level.getMinSectionY()).origin();
        var random = new LoggingRandom(new XoroshiroRandomSource(0L));
        long decorationSeed = random.setDecorationSeed(level.getSeed(), origin.getX(), origin.getZ());
        Set<Holder<net.minecraft.world.level.biome.Biome>> possible = new it.unimi.dsi.fastutil.objects.ObjectArraySet<>();
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) level.getChunk(center.x() + dx, center.z() + dz).collectBiomesInPalette(possible);
        possible.retainAll(g.getBiomeSource().possibleBiomes());
        var placer = new net.minecraft.world.level.levelgen.placement.FeaturePlacer(level, g);
        var reg = level.registryAccess().lookupOrThrow(Registries.PLACED_FEATURE);
        var structuresRegistry = level.registryAccess().lookupOrThrow(Registries.STRUCTURE);
        Map<Integer, List<net.minecraft.world.level.levelgen.structure.Structure>> byStep = structuresRegistry.stream()
            .collect(java.util.stream.Collectors.groupingBy(st -> st.step().ordinal()));
        var wa = new net.minecraft.world.level.levelgen.structure.BoundingBox(center.getMinBlockX(), level.getMinY() + 1, center.getMinBlockZ(), center.getMinBlockX() + 15, level.getMaxY(), center.getMinBlockZ() + 15);
        for (int step = 0; step < Math.max(11, featureList.size()); step++) {
            if (sm != null) {
                int index = 0;
                for (var st : byStep.getOrDefault(step, List.of())) {
                    random.setFeatureSeed(decorationSeed, index, step);
                    random.on = structuresRegistry.getKey(st).getPath().equals(name);
                    for (var start : sm.startsForStructure(center.x(), center.z(), st)) start.placeInChunk(level, sm, g, random, wa, center);
                    random.on = false;
                    index++;
                }
            }
            if (step >= featureList.size()) continue;
            it.unimi.dsi.fastutil.ints.IntSet set = new it.unimi.dsi.fastutil.ints.IntArraySet();
            for (var b : possible) {
                var fs = settings.apply(b).features();
                if (step < fs.size()) { var sfd = featureList.get(step); for (var h : fs.get(step)) set.add(sfd.indexMapping().applyAsInt(h.value())); }
            }
            int[] idx = set.toIntArray(); Arrays.sort(idx);
            var sfd = featureList.get(step);
            for (int i : idx) {
                var f = sfd.features().get(i);
                random.setFeatureSeed(decorationSeed, i, step);
                random.on = reg.getKey(f).getPath().equals(name);
                placer.placeWithBiomeCheck(f, random, origin);
                random.on = false;
            }
        }
    }

    // A WorldGenLevel over the chunks next to a center chunk, like WorldGenRegion at the
    // features step (reads and writes within one chunk of the center).
    static final int[] TRACE = System.getenv("GENDUMP_TRACE") == null ? null : Arrays.stream(System.getenv("GENDUMP_TRACE").split(",")).mapToInt(Integer::parseInt).toArray();

    static class Region implements java.lang.reflect.InvocationHandler {
        final Terrain t;
        final net.minecraft.world.level.dimension.DimensionType dim;
        final long seed;
        final net.minecraft.world.level.chunk.ChunkAccess center;
        final int ccx, ccz;
        final RandomSource random;
        final net.minecraft.world.ticks.WorldGenTickAccess<net.minecraft.world.level.block.Block> blockTicks;
        final net.minecraft.world.ticks.WorldGenTickAccess<net.minecraft.world.level.material.Fluid> fluidTicks;
        final java.util.concurrent.atomic.AtomicLong subTicks = new java.util.concurrent.atomic.AtomicLong();
        Object env;
        net.minecraft.world.level.WorldGenLevel self;

        Region(Terrain t, net.minecraft.world.level.dimension.DimensionType dim, long seed, net.minecraft.world.level.chunk.ChunkAccess center) {
            this.t = t; this.dim = dim; this.seed = seed; this.center = center;
            ccx = center.getPos().x(); ccz = center.getPos().z();
            random = t.rs.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random")).at(center.getPos().getWorldPosition());
            blockTicks = new net.minecraft.world.ticks.WorldGenTickAccess<>(p -> chunk(p.getX() >> 4, p.getZ() >> 4).getBlockTicks());
            fluidTicks = new net.minecraft.world.ticks.WorldGenTickAccess<>(p -> chunk(p.getX() >> 4, p.getZ() >> 4).getFluidTicks());
        }

        static net.minecraft.world.level.WorldGenLevel create(Terrain t, net.minecraft.world.level.dimension.DimensionType dim, long seed, net.minecraft.world.level.chunk.ChunkAccess center) {
            Region r = new Region(t, dim, seed, center);
            r.self = (net.minecraft.world.level.WorldGenLevel) java.lang.reflect.Proxy.newProxyInstance(GenDump.class.getClassLoader(),
                new Class<?>[]{net.minecraft.world.level.WorldGenLevel.class}, r);
            return r.self;
        }

        net.minecraft.world.level.chunk.ChunkAccess chunk(int x, int z) {
            // Processors of templates look at blocks they will not place, in chunks that have none yet.
            if (Math.max(Math.abs(x - ccx), Math.abs(z - ccz)) > 1) {
                if (Math.max(Math.abs(x - ccx), Math.abs(z - ccz)) > 8)
                    throw new IllegalStateException("chunk " + x + "," + z + " outside region of " + ccx + "," + ccz);
                return t.noiseBiomes(x, z);
            }
            try { return t.chunk(x, z); } catch (Exception e) { throw new RuntimeException(e); }
        }

        boolean canWrite(net.minecraft.core.BlockPos p) {
            return Math.abs((p.getX() >> 4) - ccx) <= 1 && Math.abs((p.getZ() >> 4) - ccz) <= 1;
        }

        @Override
        public Object invoke(Object proxy, java.lang.reflect.Method m, Object[] a) throws Throwable {
            String n = m.getName();
            int c = a == null ? 0 : a.length;
            switch (n) {
                case "getChunk":
                    // structure starts and references are read up to 8 chunks away
                    if ((c == 4 || c == 3) && (a[2] == net.minecraft.world.level.chunk.status.ChunkStatus.STRUCTURE_STARTS
                        || a[2] == net.minecraft.world.level.chunk.status.ChunkStatus.STRUCTURE_REFERENCES)) return t.noiseBiomes((Integer) a[0], (Integer) a[1]);
                    if (c == 4 || (c == 2 && a[0] instanceof Integer)) return chunk((Integer) a[0], (Integer) a[1]);
                    break;
                case "hasChunk": return Math.max(Math.abs((Integer) a[0] - ccx), Math.abs((Integer) a[1] - ccz)) <= 1;
                case "getBlockState": {
                    var p = (net.minecraft.core.BlockPos) a[0];
                    var st = chunk(p.getX() >> 4, p.getZ() >> 4).getBlockState(p);
                    if (READS != null && generating.endsWith(READS[0] + "]") && ccx == Integer.parseInt(READS[1]) && ccz == Integer.parseInt(READS[2]))
                        System.err.println("READ " + p.getX() + " " + p.getY() + " " + p.getZ());
                    return st;
                }
                case "getFluidState": { var p = (net.minecraft.core.BlockPos) a[0]; return chunk(p.getX() >> 4, p.getZ() >> 4).getFluidState(p); }
                case "getNearestPlayer": if (c == 5) return null; break;
                case "getSkyDarken": return 0;
                case "getBrightness": return 0; // light is not computed before the features step
                // the sky engine has no data for a column before its light step: sky 15, block 0
                case "getRawBrightness", "getMaxLocalRawBrightness": return 15;
                case "getGameTime": return 0L;
                case "getUncachedBiome": throw new UnsupportedOperationException("uncached biome");
                case "destroyBlock": if (c == 4) {
                    var p = (net.minecraft.core.BlockPos) a[0];
                    var st = self.getBlockState(p);
                    return st.isAir() ? false : self.setBlock(p, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState(), 3, (Integer) a[3]);
                } break;
                case "getBlockEntity": if (c == 1) return blockEntity((net.minecraft.core.BlockPos) a[0]); break;
                case "ensureCanWrite": return canWrite((net.minecraft.core.BlockPos) a[0]);
                case "setBlock": if (c == 4) return setBlock((net.minecraft.core.BlockPos) a[0], (net.minecraft.world.level.block.state.BlockState) a[1], (Integer) a[2]); break;
                case "addFreshEntity": return true;
                case "removeBlock": return self.setBlock((net.minecraft.core.BlockPos) a[0], net.minecraft.world.level.block.Blocks.AIR.defaultBlockState(), 3);
                case "getWorldBorder": return new net.minecraft.world.level.border.WorldBorder();
                case "getCurrentDifficultyAt": return new net.minecraft.world.DifficultyInstance(net.minecraft.world.Difficulty.NORMAL, 0L, 0L, 1.0F);
                case "getLevelData": return java.lang.reflect.Proxy.newProxyInstance(GenDump.class.getClassLoader(),
                    new Class<?>[]{net.minecraft.world.level.storage.LevelData.class}, (pp, mm, aa) -> switch (mm.getName()) {
                        case "getDifficulty" -> net.minecraft.world.Difficulty.NORMAL;
                        case "isHardcore" -> false;
                        case "getGameTime", "getDayTime" -> 0L;
                        default -> mm.isDefault() ? java.lang.reflect.InvocationHandler.invokeDefault(pp, mm, aa) : null;
                    });
                case "isClientSide": return false;
                case "registryAccess": return t.ra;
                case "enabledFeatures": return net.minecraft.world.flag.FeatureFlags.VANILLA_SET;
                case "getServer": return null;
                case "getLevel": return fakeLevel();
                case "getSeed": return seed;
                case "getBlockTicks": return blockTicks;
                case "getFluidTicks": return fluidTicks;
                case "getSeaLevel": return t.settings.seaLevel();
                case "getRandom": return random;
                case "getHeight":
                    if (c == 3) return chunk((Integer) a[1] >> 4, (Integer) a[2] >> 4).getHeight((Heightmap.Types) a[0], (Integer) a[1] & 15, (Integer) a[2] & 15) + 1;
                    if (c == 0) return dim.height();
                    break;
                case "getMinY": if (c == 0) return dim.minY(); break;
                case "anyHeightMatches": return anyHeight((Heightmap.Types) a[0], (Integer) a[1], (Integer) a[2], (Integer) a[3], (Integer) a[4], (Integer) a[5], (Integer) a[6]);
                case "setCurrentlyGenerating": generating = a[0] == null ? "" : String.valueOf(((java.util.function.Supplier<?>) a[0]).get()); return null;
                case "playSound": case "addParticle": case "levelEvent": case "gameEvent": return null;
                case "dimensionType": return dim;
                case "isStateAtPosition": return ((java.util.function.Predicate<Object>) a[1]).test(self.getBlockState((net.minecraft.core.BlockPos) a[0]));
                case "isFluidAtPosition": return ((java.util.function.Predicate<Object>) a[1]).test(self.getFluidState((net.minecraft.core.BlockPos) a[0]));
                case "getEntities": return new ArrayList<>();
                case "players": return new ArrayList<>();
                case "nextSubTickCount": return subTicks.getAndIncrement();
                case "environmentAttributes":
                    if (env == null) env = net.minecraft.world.attribute.EnvironmentAttributeSystem.builder().addStaticLayers(self).build();
                    return env;
                case "toString": return "Region[" + ccx + "," + ccz + "]";
                case "hashCode": return System.identityHashCode(proxy);
                case "equals": return proxy == a[0];
            }
            if (m.isDefault()) return java.lang.reflect.InvocationHandler.invokeDefault(proxy, m, a);
            throw new UnsupportedOperationException("Region." + n + " " + Arrays.toString(m.getParameterTypes()));
        }

        // A ServerLevel shell whose chunk source answers getGenerator() (PaleMossDecorator).
        Object fakeLevel() throws Exception {
            if (fake != null) return fake;
            var uf = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            uf.setAccessible(true);
            var u = (sun.misc.Unsafe) uf.get(null);
            var sl = u.allocateInstance(net.minecraft.server.level.ServerLevel.class);
            var cc = u.allocateInstance(net.minecraft.server.level.ServerChunkCache.class);
            var cm = u.allocateInstance(net.minecraft.server.level.ChunkMap.class);
            var ctor = net.minecraft.world.level.chunk.status.WorldGenContext.class.getDeclaredConstructors()[0];
            Object[] args = new Object[ctor.getParameterCount()];
            args[0] = sl; args[1] = t.gen;
            var ctx = ctor.newInstance(args);
            var f = net.minecraft.server.level.ChunkMap.class.getDeclaredField("worldGenContext"); f.setAccessible(true); f.set(cm, ctx);
            f = net.minecraft.server.level.ChunkMap.class.getDeclaredField("entityMap"); f.setAccessible(true); f.set(cm, new it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap<>());
            f = net.minecraft.server.level.ServerChunkCache.class.getDeclaredField("chunkMap"); f.setAccessible(true); f.set(cc, cm);
            f = net.minecraft.server.level.ServerLevel.class.getDeclaredField("chunkSource"); f.setAccessible(true); f.set(sl, cc);
            // a server shell with a template manager over the vanilla data (fossils)
            var server = u.allocateInstance(net.minecraft.server.dedicated.DedicatedServer.class);
            var storage = net.minecraft.world.level.storage.LevelStorageSource.createDefault(java.nio.file.Files.createTempDirectory("gendump")).createAccess("w");
            var stm = new net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager(Validate.RM, storage,
                net.minecraft.util.datafix.DataFixers.getDataFixer(), t.ra.lookupOrThrow(Registries.BLOCK));
            f = net.minecraft.server.MinecraftServer.class.getDeclaredField("structureTemplateManager"); f.setAccessible(true); f.set(server, stm);
            // world data that only answers enabledFeatures() (entity creation: end crystals)
            var wd = java.lang.reflect.Proxy.newProxyInstance(GenDump.class.getClassLoader(), new Class<?>[]{net.minecraft.world.level.storage.WorldData.class},
                (p, m, a) -> m.getName().equals("enabledFeatures") ? (noEntities ? net.minecraft.world.flag.FeatureFlagSet.of() : net.minecraft.world.flag.FeatureFlags.REGISTRY.allFlags()) : null);
            f = net.minecraft.server.MinecraftServer.class.getDeclaredField("worldData"); f.setAccessible(true); f.set(server, wd);
            // ServerLevel.getSeed() reads the server's world gen settings (capped processors)
            u.putObject(server, u.objectFieldOffset(net.minecraft.server.MinecraftServer.class.getDeclaredField("worldGenSettings")),
                new net.minecraft.world.level.levelgen.WorldGenSettings(new net.minecraft.world.level.levelgen.WorldOptions(seed, true, false),
                    null));
            f = net.minecraft.server.level.ServerLevel.class.getDeclaredField("server"); f.setAccessible(true); f.set(sl, server);
            // what entity constructors read from their level (structure mobs, minecarts)
            u.putObject(sl, u.objectFieldOffset(net.minecraft.world.level.Level.class.getDeclaredField("registryAccess")), t.ra);
            u.putObject(sl, u.objectFieldOffset(net.minecraft.world.level.Level.class.getDeclaredField("damageSources")), new net.minecraft.world.damagesource.DamageSources(t.ra));
            u.putObject(sl, u.objectFieldOffset(net.minecraft.world.level.Level.class.getDeclaredField("random")), RandomSource.create(0));
            u.putObject(sl, u.objectFieldOffset(net.minecraft.server.level.ServerLevel.class.getDeclaredField("structureManager")),
                new net.minecraft.world.level.StructureManager(self, new WorldOptions(seed, true, false), null));
            // Normal difficulty: structure mobs are created as on a real server.
            var ld = net.minecraft.world.level.Level.class.getDeclaredField("levelData");
            u.putObject(sl, u.objectFieldOffset(ld), java.lang.reflect.Proxy.newProxyInstance(GenDump.class.getClassLoader(),
                new Class<?>[]{net.minecraft.world.level.storage.WritableLevelData.class}, (pp, mm, aa) -> switch (mm.getName()) {
                    case "getDifficulty" -> net.minecraft.world.Difficulty.NORMAL;
                    case "isHardcore" -> false;
                    case "getGameTime", "getDayTime" -> 0L;
                    default -> mm.isDefault() ? java.lang.reflect.InvocationHandler.invokeDefault(pp, mm, aa) : null;
                }));
            fake = sl;
            return sl;
        }
        Object fake;
        String generating = "";
        // GENDUMP_READS=feature,cx,cz prints every block read while that feature decorates that chunk
        static final String[] READS = System.getenv("GENDUMP_READS") == null ? null : System.getenv("GENDUMP_READS").split(",");
        // GENDUMP_NO_ENTITIES: no entity can be created
        static boolean noEntities;

        Object blockEntity(net.minecraft.core.BlockPos pos) {
            var chunk = chunk(pos.getX() >> 4, pos.getZ() >> 4);
            var be = chunk.getBlockEntity(pos);
            if (be != null) return be;
            var tag = chunk.getBlockEntityNbt(pos);
            var state = chunk.getBlockState(pos);
            if (tag != null) {
                if ("DUMMY".equals(tag.getStringOr("id", ""))) {
                    if (!state.hasBlockEntity()) return null;
                    be = ((net.minecraft.world.level.block.EntityBlock) state.getBlock()).newBlockEntity(pos, state);
                } else {
                    be = net.minecraft.world.level.block.entity.BlockEntity.loadStatic(pos, state, tag, t.ra);
                }
                if (be != null) { chunk.setBlockEntity(be); return be; }
            }
            return null;
        }

        boolean setBlock(net.minecraft.core.BlockPos pos, net.minecraft.world.level.block.state.BlockState state, int flags) {
            if (!canWrite(pos)) {
                System.err.println("setBlock outside the write area: " + pos + " from chunk " + ccx + "," + ccz);
                return false;
            }
            var chunk = chunk(pos.getX() >> 4, pos.getZ() >> 4);
            if (TRACE != null && pos.getX() >= TRACE[0] && pos.getX() <= TRACE[3] && pos.getY() >= TRACE[1] && pos.getY() <= TRACE[4] && pos.getZ() >= TRACE[2] && pos.getZ() <= TRACE[5]) {
                StringBuilder sb = new StringBuilder();
                for (var f : Thread.currentThread().getStackTrace()) {
                    String cn = f.getClassName();
                    if (cn.contains("levelgen.feature") || cn.contains("levelgen.placement")) {
                        String sn = cn.substring(cn.lastIndexOf('.') + 1);
                        if (!sn.startsWith("PlacedFeature") && !sn.startsWith("ConfiguredFeature")) sb.append(' ').append(sn).append('.').append(f.getMethodName());
                    }
                }
                System.err.println("TRACE " + ccx + "," + ccz + " " + pos.getX() + " " + pos.getY() + " " + pos.getZ() + " " + state + " f" + flags + sb);
            }
            var old = chunk.setBlockState(pos, state, flags);
            if (state.hasBlockEntity()) {
                var tag = new net.minecraft.nbt.CompoundTag();
                tag.putInt("x", pos.getX()); tag.putInt("y", pos.getY()); tag.putInt("z", pos.getZ());
                tag.putString("id", "DUMMY");
                chunk.setBlockEntityNbt(tag);
            } else if (old != null && old.hasBlockEntity()) {
                chunk.removeBlockEntity(pos);
            }
            if ((flags & 16) == 0) {
                var pp = state.getPostProcessPos(self, pos);
                if (pp != null) chunk(pp.getX() >> 4, pp.getZ() >> 4).markPosForPostProcessing(pp);
            }
            return true;
        }

        boolean anyHeight(Heightmap.Types type, int minX, int minZ, int maxX, int maxZ, int lo, int hi) {
            for (int chz = minZ >> 4; chz <= maxZ >> 4; chz++) {
                int zf = Math.max(minZ, chz << 4), zt = Math.min(maxZ, (chz << 4) + 15);
                for (int chx = minX >> 4; chx <= maxX >> 4; chx++) {
                    var hm = chunk(chx, chz).getHeightmap(type);
                    int xf = Math.max(minX, chx << 4), xt = Math.min(maxX, (chx << 4) + 15);
                    for (int x = xf; x <= xt; x++) for (int z = zf; z <= zt; z++) {
                        int h = hm.getFirstAvailable(x & 15, z & 15);
                        if (h >= lo && h <= hi) return true;
                    }
                }
            }
            return false;
        }
    }
}
