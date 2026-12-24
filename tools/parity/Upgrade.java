// Vanilla's own upgrade of saved data, for comparing with Flint's (src/world/datafix):
//   Upgrade OUT IN...
// IN: a world's folder (its chunks, mobs, points of interest, players and data files), a jar or a
// data pack (.zip) with structure templates, or a .txt with lines "KIND VERSION SNBT". OUT gets every record twice: as
// it was and as vanilla makes it. Compile and run with the server's jar and libraries.
import com.mojang.datafixers.DSL;
import com.mojang.datafixers.DataFixUtils;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixTypes;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.References;

public class Upgrade {
    static DataOutputStream out;
    static int written, failed;

    static void put(String kind, String name, CompoundTag old) throws IOException {
        put(kind, name, old, old.getIntOr("DataVersion", kind.equals("structure") ? 500 : -1));
    }

    static void put(String kind, String name, CompoundTag old, int version) throws IOException {
        DataFixTypes type = switch (kind) {
            case "chunk" -> DataFixTypes.CHUNK;
            case "entities" -> DataFixTypes.ENTITY_CHUNK;
            case "poi" -> DataFixTypes.POI_CHUNK;
            case "player" -> DataFixTypes.PLAYER;
            case "structure" -> DataFixTypes.STRUCTURE;
            case "level" -> DataFixTypes.LEVEL;
            case "world_gen" -> DataFixTypes.WORLD_GEN_SETTINGS;
            case "scoreboard" -> DataFixTypes.SAVED_DATA_SCOREBOARD;
            case "map" -> DataFixTypes.SAVED_DATA_MAP_DATA;
            case "raids" -> DataFixTypes.SAVED_DATA_RAIDS;
            case "random_sequences" -> DataFixTypes.SAVED_DATA_RANDOM_SEQUENCES;
            case "chunks" -> DataFixTypes.SAVED_DATA_FORCED_CHUNKS;
            case "world_border" -> DataFixTypes.SAVED_DATA_WORLD_BORDER;
            case "custom_boss_events" -> DataFixTypes.SAVED_DATA_CUSTOM_BOSS_EVENTS;
            case "last_id" -> DataFixTypes.SAVED_DATA_MAP_INDEX;
            default -> throw new IllegalArgumentException(kind);
        };
        CompoundTag fixed;
        try {
            fixed = type.updateToCurrentVersion(DataFixers.getDataFixer(), old.copy(), version);
        } catch (RuntimeException e) {
            failed++;
            if (failed < 20) {
                System.err.println(kind + " " + name + ": vanilla fails: " + String.valueOf(e.getMessage()).lines().findFirst().orElse(""));
            }
            return;
        }
        out.writeUTF(kind);
        out.writeUTF(name);
        out.writeInt(version);
        for (CompoundTag t : new CompoundTag[] {old, fixed}) {
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            NbtIo.write(t, new DataOutputStream(b));
            out.writeInt(b.size());
            b.writeTo(out);
        }
        written++;
    }

    /** Whether that version had all of these: vanilla leaves a list alone if it doesn't know one thing in it. */
    static boolean known(DSL.TypeReference what, ListTag list, int version) {
        var types = DataFixers.getDataFixer().getSchema(DataFixUtils.makeKey(version)).findChoiceType(what);
        return list.compoundStream().allMatch(c -> c.getString("id").filter(id -> types.types().containsKey(id)).isPresent()
            && known(what, c.getListOrEmpty("Passengers"), version));
    }

    static CompoundTag read(InputStream in) throws IOException {
        return NbtIo.read(new DataInputStream(new BufferedInputStream(in)), NbtAccounter.unlimitedHeap());
    }

    static void region(String kind, Path file, String dimension, int most) throws IOException {
        byte[] all = Files.readAllBytes(file);
        if (all.length < 8192) {
            return;
        }
        DataInputStream head = new DataInputStream(new ByteArrayInputStream(all));
        for (int i = 0; i < 1024 && most > 0; i++) {
            int at = (head.readInt() >>> 8) * 4096;
            if (at == 0 || at + 5 > all.length) {
                continue;
            }
            DataInputStream d = new DataInputStream(new ByteArrayInputStream(all, at, all.length - at));
            int len = d.readInt() - 1, how = d.readByte();
            InputStream body = new ByteArrayInputStream(all, at + 5, len);
            CompoundTag c = read(how == 1 ? new GZIPInputStream(body) : how == 2 ? new InflaterInputStream(body) : body);
            if (kind.equals("chunk")) {
                CompoundTag context = new CompoundTag();
                context.putString("dimension", dimension);
                c.put("__context", context);
            }
            put(kind, file + "#" + i, c);
            most--;
        }
    }

    static List<Path> in(Path dir, String end) throws IOException {
        if (!Files.isDirectory(dir)) {
            return List.of();
        }
        try (Stream<Path> s = Files.list(dir)) {
            return s.filter(p -> p.toString().endsWith(end)).sorted().toList();
        }
    }

    static void world(Path w) throws IOException {
        int most = Integer.getInteger("chunks", 1024);
        for (String[] d : new String[][] {{"", "overworld"}, {"DIM-1", "the_nether"}, {"DIM1", "the_end"}}) {
            Path dir = w.resolve(d[0]);
            for (Path p : in(dir.resolve("region"), ".mca")) {
                region("chunk", p, "minecraft:" + d[1], most);
            }
            for (Path p : in(dir.resolve("entities"), ".mca")) {
                region("entities", p, "", 1024);
            }
            for (Path p : in(dir.resolve("poi"), ".mca")) {
                region("poi", p, "", 1024);
            }
            for (Path p : in(dir.resolve("data"), ".dat")) {
                String n = p.getFileName().toString().replace(".dat", "");
                String kind = n.startsWith("map_") ? "map" : n.startsWith("raids") ? "raids" : n.equals("idcounts") ? "last_id" : n;
                if (List.of("map", "raids", "last_id", "chunks", "scoreboard", "random_sequences", "world_border").contains(kind)) {
                    put(kind, p.toString(), NbtIo.readCompressed(p, NbtAccounter.unlimitedHeap()));
                }
            }
        }
        for (Path p : in(w.resolve("playerdata"), ".dat")) {
            put("player", p.toString(), NbtIo.readCompressed(p, NbtAccounter.unlimitedHeap()));
        }
        CompoundTag level = NbtIo.readCompressed(w.resolve("level.dat"), NbtAccounter.unlimitedHeap()).getCompoundOrEmpty("Data");
        put("level", w + "/level.dat", level);
        level.getCompound("WorldGenSettings").ifPresent(s -> {
            try {
                put("world_gen", w + "/level.dat", s, level.getIntOr("DataVersion", -1));
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            }
        });
    }

    static void jar(InputStream in, String name) throws IOException {
        ZipInputStream z = new ZipInputStream(in);
        for (ZipEntry e; (e = z.getNextEntry()) != null; ) {
            String n = e.getName();
            if (n.startsWith("META-INF/versions/") && n.endsWith(".jar")) {
                jar(new ByteArrayInputStream(z.readAllBytes()), name);
            } else if (n.startsWith("data/") && n.contains("/structure") && n.endsWith(".nbt")) {
                byte[] file = z.readAllBytes();
                try {
                    put("structure", name + "!" + n, read(new GZIPInputStream(new ByteArrayInputStream(file))));
                } catch (ZipException broken) {
                    System.err.println(name + "!" + n + ": " + broken.getMessage());
                }
            }
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0]), 1 << 20));
        for (String a : args) {
            Path p = Path.of(a);
            if (a.equals(args[0])) {
                continue;
            }
            if (Files.isDirectory(p)) {
                world(p);
            } else if (a.endsWith(".jar") || a.endsWith(".zip")) {
                jar(Files.newInputStream(p), a);
            } else {
                int n = 0;
                for (String line : Files.readAllLines(p)) {
                    n++;
                    if (!line.isBlank() && !line.startsWith("#")) {
                        String[] part = line.split(" ", 3);
                        CompoundTag c = TagParser.parseCompoundFully(part[2]);
                        int version = Integer.parseInt(part[1]);
                        if (known(References.ENTITY, c.getListOrEmpty("Entities"), version)
                            && known(References.BLOCK_ENTITY, c.getListOrEmpty("block_entities"), version)) {
                            put(part[0], p + ":" + n, c, version);
                        }
                    }
                }
            }
        }
        out.close();
        System.err.println(written + " records, " + failed + " vanilla can't upgrade");
        System.exit(0);
    }
}
