import java.lang.reflect.*;
import java.util.*;

/** The plain values of a packet (numbers, names, texts) in the order of its fields, on one line:
 *  the same recording read by two versions is compared by these (values.py). What each version
 *  numbers in its own way (blocks, items, mobs) is left out. */
class Values {
    static String of(Object p) {
        var out = new ArrayList<String>();
        try { add(p, "", 0, out); } catch (Throwable t) { out.add("?=" + t.getClass().getSimpleName()); }
        return p.getClass().getSimpleName() + "\t" + String.join("\t", out);
    }

    private static void add(Object o, String name, int deep, List<String> out) throws Exception {
        if (deep > 5 || out.size() > 60) return;
        if (o == null) { out.add(name + "=null"); return; }
        if (o instanceof Optional<?> p) { add(p.orElse(null), name, deep, out); return; }
        if (o instanceof OptionalInt p) { add(p.isPresent() ? p.getAsInt() : null, name, deep, out); return; }
        if (o instanceof Float || o instanceof Double) { out.add(name + "=" + String.format(Locale.ROOT, "%.2f", ((Number) o).doubleValue())); return; }
        if (o instanceof Number || o instanceof Boolean || o instanceof UUID) { out.add(name + "=" + o); return; }
        if (o instanceof Enum<?> e) { out.add(name + "=" + e.name()); return; }
        if (o instanceof String s) { out.add(name + "=" + s.replaceAll("\\s", "_")); return; }
        if (o instanceof BitSet b) { out.add(name + "=" + b); return; }
        if (o.getClass().isArray()) {
            for (int i = 0; i < Math.min(Array.getLength(o), 8); i++) add(Array.get(o, i), name, deep + 1, out);
            return;
        }
        if (o instanceof Collection<?> c) {
            out.add(name + ".size=" + c.size());
            int n = 0;
            for (var e : c) if (n++ < 4) add(e, name, deep + 1, out);
            return;
        }
        if (o instanceof Map<?, ?> m) { out.add(name + ".size=" + m.size()); return; }
        String of = o.getClass().getName();
        if (!of.startsWith("net.minecraft.") || of.contains("$$Lambda")) return;
        for (String skip : List.of("core.Holder", "core.Registry", "core.MappedRegistry", "world.level.block.", "world.item.", "world.entity.EntityType", "network.chat.", "advancements.", "nbt.", "sounds.", "commands."))
            if (of.startsWith("net.minecraft." + skip)) return;
        var kinds = new ArrayDeque<Class<?>>();
        for (Class<?> k = o.getClass(); k != null && k != Object.class; k = k.getSuperclass()) kinds.push(k);
        for (var k : kinds) for (var f : k.getDeclaredFields()) {
            if (Modifier.isStatic(f.getModifiers()) || f.isSynthetic()) continue;
            f.setAccessible(true);
            add(f.get(o), f.getName(), deep + 1, out);
        }
    }
}
