// Vanilla's own upgrade of the names of blocks and items, for tools/gen_old_blocks.py. Reads lines
//   B VERSION name[key=value,...]    a block state
//   I VERSION name                   an item
//   N 0 ID*16+DATA                   a block by its number, before 1.13
//   D 0 name.DAMAGE                  an item before 1.13
// (names with `minecraft:`) and answers each with a line: what it is today, or `-`. With the argument
// `states`: every block state of 1.12 by its name then and now, `OLD|NEW`.
import com.mojang.datafixers.DSL;
import com.mojang.serialization.Dynamic;
import java.io.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.*;

public class OldBlocks {
    static int now;

    static Tag update(DSL.TypeReference kind, Tag t, int from) {
        return DataFixers.getDataFixer().update(kind, new Dynamic<>(NbtOps.INSTANCE, t), from, now).getValue();
    }

    static String text(CompoundTag c) {
        String name = c.getString("id").or(() -> c.getString("Name")).orElse("-");
        CompoundTag p = c.getCompound("properties").or(() -> c.getCompound("Properties")).orElse(new CompoundTag());
        StringJoiner out = new StringJoiner(",", "[", "]");
        new TreeSet<>(p.keySet()).forEach(k -> out.add(k + "=" + p.getString(k).orElse("?")));
        return p.isEmpty() ? name : name + out;
    }

    static String numbered(int number) {
        Dynamic<?> d = BlockStateData.getTag(number);
        return text((CompoundTag) update(References.BLOCK_STATE, d.convert(NbtOps.INSTANCE).getValue(), 1451));
    }

    static CompoundTag state(String s) {
        CompoundTag c = new CompoundTag();
        int i = s.indexOf('[');
        c.putString("Name", i < 0 ? s : s.substring(0, i));
        if (i >= 0 && i + 2 < s.length()) {
            CompoundTag p = new CompoundTag();
            for (String kv : s.substring(i + 1, s.length() - 1).split(",")) {
                p.putString(kv.substring(0, kv.indexOf('=')), kv.substring(kv.indexOf('=') + 1));
            }
            c.put("Properties", p);
        }
        return c;
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        now = SharedConstants.getCurrentVersion().dataVersion().version();
        System.err.println("to " + now);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out), false);
        if (a.length > 0) {
            var f = BlockStateData.class.getDeclaredField("ID_BY_OLD");
            f.setAccessible(true);
            for (var e : ((Map<?, ?>) f.get(null)).entrySet()) {
                String old = text((CompoundTag) ((Dynamic<?>) e.getKey()).convert(NbtOps.INSTANCE).getValue());
                out.println(old + "|" + numbered((Integer) e.getValue()));
            }
            out.flush();
            return;
        }
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        for (String line; (line = in.readLine()) != null; ) {
            String[] w = line.split(" ", 3);
            int from = Integer.parseInt(w[1]);
            out.println(switch (w[0]) {
                case "B" -> text((CompoundTag) update(References.BLOCK_STATE, state(w[2]), from));
                case "N" -> numbered(Integer.parseInt(w[2]));
                case "I" -> update(References.ITEM_NAME, StringTag.valueOf(w[2]), from).asString().orElse("-");
                case "D" -> {
                    int dot = w[2].lastIndexOf('.');
                    String s = ItemStackTheFlatteningFix.updateItem(w[2].substring(0, dot), Integer.parseInt(w[2].substring(dot + 1)));
                    yield s == null ? "-" : update(References.ITEM_NAME, StringTag.valueOf(s), 1451).asString().orElse("-");
                }
                default -> throw new IllegalArgumentException(line);
            });
        }
        out.flush();
    }
}
