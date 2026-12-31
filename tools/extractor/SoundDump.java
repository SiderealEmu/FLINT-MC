import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.regex.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;

/**
 * Writes src/assets/block_sounds.bin: which block sound set (data/minecraft/block_sound_set/<name>.json)
 * each block state uses. Run with the vanilla server jar and its libraries on the classpath (Java 25):
 *   java -cp <jar>:<libraries>:. SoundDump ../../src/assets/block_sounds.bin
 * Layout: u8 set count, then per set u8 name length, the name (without "minecraft:") and u8 flags
 * (1 = in the block_sound_set tag minecraft:sounds_wooden); then the per-state set index (Java
 * state id order; 255 for a state without one) as runs: u16 little-endian length, u8 index. The
 * sets' volumes, pitches and sound events are read from the data pack at run time.
 */
public class SoundDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var reg = Block.BLOCK_STATE_REGISTRY;
        int n = reg.size();
        String[] key = new String[n];
        TreeSet<String> names = new TreeSet<>();
        for (int id = 0; id < n; id++) {
            var k = reg.byId(id).getSounds();
            if (k.isPresent()) {
                key[id] = k.get().identifier().getPath();
                names.add(key[id]);
            }
        }
        if (names.size() > 255) throw new IllegalStateException("too many sound sets");
        Set<String> wooden = tag("sounds_wooden");
        List<String> list = new ArrayList<>(names);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(list.size());
        for (String s : list) {
            byte[] b = s.getBytes(StandardCharsets.UTF_8);
            out.write(b.length);
            out.write(b);
            out.write(wooden.contains(s) ? 1 : 0);
        }
        for (int id = 0; id < n; ) {
            int v = key[id] == null ? 255 : list.indexOf(key[id]);
            int len = 1;
            while (id + len < n && len < 65535 && Objects.equals(key[id + len], key[id])) len++;
            out.write(len & 255);
            out.write(len >> 8);
            out.write(v);
            id += len;
        }
        try (FileOutputStream f = new FileOutputStream(args[0])) { out.writeTo(f); }
        System.out.println(list.size() + " sound sets, " + n + " states");
    }

    /** The plain entries of a block_sound_set tag in the jar's data pack (no nested tags in 26.4.1). */
    static Set<String> tag(String name) throws IOException {
        Set<String> out = new HashSet<>();
        try (InputStream in = SoundDump.class.getResourceAsStream("/data/minecraft/tags/block_sound_set/" + name + ".json")) {
            String json = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            Matcher m = Pattern.compile("\"(#?)minecraft:([a-z0-9_/]+)\"").matcher(json);
            while (m.find()) {
                if (!m.group(1).isEmpty()) throw new IllegalStateException("nested tag " + m.group(2));
                out.add(m.group(2));
            }
        }
        return out;
    }
}
