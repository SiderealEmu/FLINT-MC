package flint.tools;

import flint.tools.Api.Member;
import flint.tools.Api.Named;
import flint.tools.Api.Type;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * Writes the Java code that brings values from a plugin's objects into the memory it shares with the
 * server and back: the "canonical ABI" of WebAssembly components.
 *
 * <p>What a value is made of there is a list of plain numbers ({@link #flat}), or bytes in memory
 * ({@link #size}). For each type that is needed a method is written, once ({@link #methods}).
 */
final class Abi {
    private final Api api;
    private final Names names;
    private final Set<String> asked = new HashSet<>();
    private final Deque<Runnable> wanted = new ArrayDeque<>();
    private final StringBuilder out = new StringBuilder();
    private int count;

    Abi(Api api, Names names) {
        this.api = api;
        this.names = names;
    }

    // ----- how values are laid out -----

    /** The payloads of what is one of several, null where there is none. */
    private List<Type> cases(Type t) {
        if (t.is("option")) return java.util.Arrays.asList(null, t.first());
        if (t.is("result")) return t.of();
        return api.named(t).members().stream().map(Member::type).toList();
    }

    private boolean oneOf(Type t) {
        return t.is("option") || t.is("result") || api.is(t, "variant");
    }

    private List<Type> parts(Type t) {
        return t.is("tuple") ? t.of() : api.named(t).members().stream().map(Member::type).toList();
    }

    private static int up(int n, int align) {
        return (n + align - 1) / align * align;
    }

    int align(Type t) {
        return switch (t.kind()) {
            case "bool", "u8", "s8" -> 1;
            case "u16", "s16" -> 2;
            case "u64", "s64", "f64" -> 8;
            case "u32", "s32", "f32", "char", "string", "list" -> 4;
            default -> {
                if (api.is(t, "enum")) yield 1;
                if (api.is(t, "flags")) yield size(t);
                List<Type> of = oneOf(t) ? cases(t) : parts(t);
                yield of.stream().filter(p -> p != null).mapToInt(this::align).max().orElse(1);
            }
        };
    }

    int size(Type t) {
        return switch (t.kind()) {
            case "string", "list" -> 8;
            case "bool", "u8", "s8", "u16", "s16", "u32", "s32", "u64", "s64", "f32", "f64", "char" -> align(t);
            default -> {
                if (api.is(t, "enum")) yield 1;
                if (api.is(t, "flags")) {
                    int n = api.named(t).members().size();
                    if (n > 32) throw new IllegalStateException("more than 32 flags in " + t.name());
                    yield n <= 8 ? 1 : n <= 16 ? 2 : 4;
                }
                if (oneOf(t)) yield up(payload(t) + cases(t).stream().filter(p -> p != null).mapToInt(this::size).max().orElse(0), align(t));
                int at = 0;
                for (Type p : parts(t)) at = up(at, align(p)) + size(p);
                yield up(at, align(t));
            }
        };
    }

    /** Where in one of several what it holds begins. */
    private int payload(Type t) {
        if (cases(t).size() > 256) throw new IllegalStateException("more than 256 cases in " + t.name());
        return cases(t).stream().filter(p -> p != null).mapToInt(this::align).max().orElse(1);
    }

    private List<Integer> places(List<Type> parts) {
        List<Integer> out = new ArrayList<>();
        int at = 0;
        for (Type p : parts) {
            at = up(at, align(p));
            out.add(at);
            at += size(p);
        }
        return out;
    }

    /** The numbers a value is made of when it is handed over without memory, as Java types. */
    List<String> flat(Type t) {
        return switch (t.kind()) {
            case "bool", "u8", "s8", "u16", "s16", "u32", "s32", "char" -> List.of("int");
            case "u64", "s64" -> List.of("long");
            case "f32" -> List.of("float");
            case "f64" -> List.of("double");
            case "string", "list" -> List.of("int", "int");
            default -> {
                if (api.is(t, "enum") || api.is(t, "flags")) yield List.of("int");
                List<String> of = new ArrayList<>();
                if (!oneOf(t)) {
                    parts(t).forEach(p -> of.addAll(flat(p)));
                    yield of;
                }
                for (Type p : cases(t)) {
                    if (p == null) continue;
                    List<String> own = flat(p);
                    for (int i = 0; i < own.size(); i++) {
                        if (i == of.size()) of.add(own.get(i));
                        else if (!of.get(i).equals(own.get(i))) of.set(i, Set.of(of.get(i), own.get(i)).equals(Set.of("int", "float")) ? "int" : "long");
                    }
                }
                of.add(0, "int");
                yield of;
            }
        };
    }

    List<String> flat(List<Type> types) {
        return types.stream().flatMap(t -> flat(t).stream()).toList();
    }

    /** How a type lies in memory, for Flint's own check (`src/plugin/java.rs`): size, alignment, where its parts are and its numbers. */
    String layout(Type t) {
        List<Integer> parts = oneOf(t) ? List.of(payload(t)) : api.is(t, "enum") || api.is(t, "flags") ? List.of() : places(parts(t));
        String numbers = String.join("", flat(t).stream().map(n -> n.substring(0, 1)).toList());
        return t.name() + " " + size(t) + " " + align(t) + " " + parts.toString().replace(" ", "") + " " + numbers;
    }

    /** A number where one of another kind has its place, as different cases share theirs. */
    private static String joined(String value, String from, String to) {
        if (from.equals(to)) return value;
        String bits = switch (from) {
            case "float" -> "Float.floatToRawIntBits(" + value + ")";
            case "double" -> "Double.doubleToRawLongBits(" + value + ")";
            default -> value;
        };
        return to.equals("long") && !from.equals("double") ? "(" + bits + " & 0xFFFFFFFFL)" : bits;
    }

    private static String parted(String value, String from, String to) {
        if (from.equals(to)) return value;
        String whole = from.equals("long") && !to.equals("double") ? "(int) " + value : value;
        return switch (to) {
            case "float" -> "Float.intBitsToFloat(" + whole + ")";
            case "double" -> "Double.longBitsToDouble(" + whole + ")";
            default -> whole;
        };
    }

    // ----- the methods -----

    /** The name of a type in the names of methods. */
    private String called(Type t) {
        if (t == null) return "Nothing";
        String own = t.is("named") ? Names.pascal(t.name()) : Names.pascal(t.kind());
        return own + String.join("", t.of().stream().map(this::called).toList());
    }

    /** The name of a method, which is written if it is not there yet. */
    private String method(String doing, Type t, Runnable write) {
        String name = doing + called(t);
        if (asked.add(name)) wanted.add(write);
        return "Codec." + name;
    }

    private String fresh(String stem) {
        return stem + count++;
    }

    /** All the methods that were asked for. */
    String methods() {
        while (!wanted.isEmpty()) wanted.poll().run();
        return out.toString();
    }

    private void line(String text) {
        out.append(text).append('\n');
    }

    private static boolean plain(Type t) {
        return t.of().isEmpty() && !t.is("named");
    }

    /** Lists that Java has as arrays of numbers. */
    private static boolean numbers(Type t) {
        return t.is("list") && Names.ARRAYS.containsKey(t.first().kind());
    }

    /** An expression for the value of this type at an address. */
    String load(Type t, String at) {
        return switch (t.kind()) {
            case "bool" -> "Memory.u8(" + at + ") != 0";
            case "char" -> "(char) Memory.i32(" + at + ")";
            case "u8", "s8", "u16", "s16" -> "Memory." + t.kind() + "(" + at + ")";
            case "u32", "s32" -> "Memory.i32(" + at + ")";
            case "u64", "s64" -> "Memory.i64(" + at + ")";
            case "f32", "f64", "string" -> "Memory." + t.kind() + "(" + at + ")";
            default -> {
                if (api.is(t, "enum")) yield names.type(t) + ".ALL[Memory.u8(" + at + ")]";
                if (api.is(t, "flags")) yield flags(t, "Memory." + (size(t) == 4 ? "i32" : "u" + 8 * size(t)) + "(" + at + ")");
                if (t.is("list")) yield list(t, "Memory.i32(" + at + ")", "Memory.i32(" + plus(at, 4) + ")");
                yield method("load", t, () -> writeLoad(t)) + "(" + at + ")";
            }
        };
    }

    private String flags(Type t, String bits) {
        String own = "flint." + Names.pascal(t.name());
        return "Memory.flags(" + own + ".ALL, " + bits + ", " + own + ".class)";
    }

    private static String plus(String at, int n) {
        return n == 0 ? at : at + " + " + n;
    }

    private String list(Type t, String at, String length) {
        if (numbers(t)) return "Memory." + t.first().kind() + "s(" + at + ", " + length + ")";
        return method("load", t, () -> {
            Type of = t.first();
            line("    static " + names.type(t) + " load" + called(t) + "(int at, int length) {");
            line("        " + names.type(t) + " all = new java.util.ArrayList<>(length);");
            line("        for (int i = 0; i < length; i++) all.add(" + load(of, "at + i * " + size(of)) + ");");
            line("        return all;\n    }\n");
        }) + "(" + at + ", " + length + ")";
    }

    private void writeLoad(Type t) {
        line("    static " + names.boxed(t) + " load" + called(t) + "(int at) {");
        if (oneOf(t)) {
            String inside = plus("at", payload(t));
            if (t.is("option")) {
                line("        return Memory.u8(at) == 0 ? null : " + load(t.first(), inside) + ";");
            } else if (t.is("result")) {
                line("        return Memory.u8(at) == 0 ? new Result<>(" + (t.first() == null ? "null" : load(t.first(), inside)) + ", null) : new Result<>(null, " + load(t.of().get(1), inside) + ");");
            } else {
                line("        return switch (Memory.u8(at)) {");
                cases(t, p -> load(p, inside));
            }
        } else {
            List<Integer> places = places(parts(t));
            made(t, i -> load(parts(t).get(i), plus("at", places.get(i))));
        }
        line("    }\n");
    }

    private void cases(Type t, java.util.function.Function<Type, String> held) {
        List<Member> all = api.named(t).members();
        for (int i = 0; i < all.size(); i++) {
            Member m = all.get(i);
            String value = m.type() == null ? names.type(t) + "." + Names.capitals(m.name()) : names.type(t) + "." + Names.camel(m.name()) + "(" + held.apply(m.type()) + ")";
            line("            " + (i == all.size() - 1 ? "default" : "case " + i) + " -> " + value + ";");
        }
        line("        };");
    }

    private void made(Type t, java.util.function.IntFunction<String> part) {
        if (t.is("tuple")) {
            List<String> of = new ArrayList<>();
            for (int i = 0; i < t.of().size(); i++) of.add(part.apply(i));
            line("        return new " + Names.TUPLES[t.of().size()] + "<>(" + String.join(", ", of) + ");");
            return;
        }
        List<Member> fields = api.named(t).members();
        line("        " + names.type(t) + " made = new " + names.type(t) + "((Memory) null);");
        for (int i = 0; i < fields.size(); i++) line("        made." + Names.camel(fields.get(i).name()) + " = " + part.apply(i) + ";");
        line("        return made;");
    }

    /** An expression for the value of this type that these numbers are. */
    String lift(Type t, List<String> of) {
        String first = of.get(0);
        return switch (t.kind()) {
            case "bool" -> first + " != 0";
            case "char" -> "(char) " + first;
            case "u8", "s8", "u16", "s16", "u32", "s32", "u64", "s64", "f32", "f64" -> first;
            case "string" -> "Memory.string(" + first + ", " + of.get(1) + ")";
            case "list" -> list(t, first, of.get(1));
            default -> {
                if (api.is(t, "enum")) yield names.type(t) + ".ALL[" + first + "]";
                if (api.is(t, "flags")) yield flags(t, first);
                yield method("lift", t, () -> writeLift(t)) + "(" + String.join(", ", of) + ")";
            }
        };
    }

    private void writeLift(Type t) {
        List<String> flat = flat(t), taken = new ArrayList<>(), given = new ArrayList<>();
        for (int i = 0; i < flat.size(); i++) {
            taken.add(flat.get(i) + " a" + i);
            given.add("a" + i);
        }
        line("    static " + names.boxed(t) + " lift" + called(t) + "(" + String.join(", ", taken) + ") {");
        java.util.function.Function<Type, String> held = p -> {
            List<String> own = flat(p), parts = new ArrayList<>();
            for (int i = 0; i < own.size(); i++) parts.add(parted("a" + (i + 1), flat.get(i + 1), own.get(i)));
            return lift(p, parts);
        };
        if (t.is("option")) {
            line("        return a0 == 0 ? null : " + held.apply(t.first()) + ";");
        } else if (t.is("result")) {
            line("        return a0 == 0 ? new Result<>(" + (t.first() == null ? "null" : held.apply(t.first())) + ", null) : new Result<>(null, " + held.apply(t.of().get(1)) + ");");
        } else if (oneOf(t)) {
            line("        return switch (a0) {");
            cases(t, held);
        } else {
            int at = 0;
            List<List<String>> parts = new ArrayList<>();
            for (Type p : parts(t)) {
                int n = flat(p).size();
                parts.add(given.subList(at, at + n));
                at += n;
            }
            made(t, i -> lift(parts(t).get(i), parts.get(i)));
        }
        line("    }\n");
    }

    /** A statement that puts a value of this type at an address. */
    String store(Type t, String at, String value) {
        return switch (t.kind()) {
            case "bool" -> "Memory.put8(" + at + ", " + value + " ? 1 : 0);";
            case "u8", "s8" -> "Memory.put8(" + at + ", " + value + ");";
            case "u16", "s16" -> "Memory.put16(" + at + ", " + value + ");";
            case "u32", "s32", "char" -> "Memory.put32(" + at + ", " + value + ");";
            case "u64", "s64" -> "Memory.put64(" + at + ", " + value + ");";
            case "f32", "f64" -> "Memory.put" + t.kind() + "(" + at + ", " + value + ");";
            case "string" -> "Memory.put(" + at + ", " + value + ");";
            default -> {
                if (api.is(t, "enum")) yield "Memory.put8(" + at + ", " + value + ".ordinal());";
                if (api.is(t, "flags")) yield "Memory.put" + 8 * size(t) + "(" + at + ", Memory.bits(" + value + "));";
                if (numbers(t)) yield "Memory.put(" + at + ", " + value + (t.first().is("u16") ? ", 2);" : ");");
                yield method("store", t, () -> writeStore(t)) + "(" + at + ", " + value + ");";
            }
        };
    }

    private void writeStore(Type t) {
        line("    static void store" + called(t) + "(int at, " + names.type(t) + " value) {");
        if (t.is("list")) {
            line("        Memory.put32(at, " + place(t, "value") + ");");
            line("        Memory.put32(at + 4, value.size());");
        } else if (t.is("option")) {
            line("        Memory.put8(at, value == null ? 0 : 1);");
            line("        if (value != null) " + store(t.first(), plus("at", payload(t)), "value"));
        } else if (t.is("result")) {
            throw new IllegalStateException("plugins say no results but `result<_, string>`, which `Exports` does itself");
        } else if (oneOf(t)) {
            line("        Memory.put8(at, value.tag);");
            line("        switch (value.tag) {");
            List<Type> cases = cases(t);
            for (int i = 0; i < cases.size(); i++) {
                Type p = cases.get(i);
                if (p != null) line("            case " + i + " -> " + store(p, plus("at", payload(t)), "(" + names.boxed(p) + ") value.held"));
            }
            line("            default -> {}\n        }");
        } else {
            List<Type> parts = parts(t);
            List<Integer> places = places(parts);
            for (int i = 0; i < parts.size(); i++) line("        " + store(parts.get(i), plus("at", places.get(i)), part(t, i, "value")));
        }
        line("    }\n");
    }

    /** The value of a field, which is told by its name if it is missing. */
    private String part(Type t, int i, String value) {
        if (t.is("tuple")) return value + "." + Names.PARTS[i] + "()";
        Member field = api.named(t).members().get(i);
        String own = value + "." + Names.camel(field.name());
        boolean needed = !field.type().is("option") && !Names.PRIMITIVES.containsKey(field.type().kind());
        return needed ? "Memory.given(" + own + ", \"" + Names.pascal(t.name()) + "." + Names.camel(field.name()) + "\")" : own;
    }

    /** An expression that puts what is in a list into memory, and is its address. */
    private String place(Type t, String value) {
        return method("place", t, () -> {
            Type of = t.first();
            line("    static int place" + called(t) + "(" + names.type(t) + " all) {");
            line("        int at = Memory.alloc(all.size() * " + size(of) + ", " + align(of) + "), next = at;");
            line("        for (" + names.type(of) + " one : all) {");
            line("            " + store(of, "next", "one"));
            line("            next += " + size(of) + ";\n        }");
            line("        return at;\n    }\n");
        }) + "(" + value + ")";
    }

    /** Writes the statements that make numbers of a value. Returns what those are called. */
    List<String> lower(Type t, String value, StringBuilder code, String indent) {
        switch (t.kind()) {
            case "bool":
                return List.of("(" + value + " ? 1 : 0)");
            case "u8", "s8", "u16", "s16", "u32", "s32", "u64", "s64", "f32", "f64", "char":
                return List.of(value);
            case "string": {
                String at = fresh("s");
                code.append(indent).append("int ").append(at).append(" = Memory.place(").append(value).append("), ").append(at).append("n = Memory.length;\n");
                return List.of(at, at + "n");
            }
            case "list": {
                String at = fresh("l");
                boolean numbers = numbers(t);
                String put = numbers ? "Memory.place(" + value + (t.first().is("u16") ? ", 2)" : ")") : place(t, value);
                code.append(indent).append("int ").append(at).append(" = ").append(put).append(", ").append(at).append("n = ").append(value).append(numbers ? ".length;\n" : ".size();\n");
                return List.of(at, at + "n");
            }
            default:
        }
        if (api.is(t, "enum")) return List.of(value + ".ordinal()");
        if (api.is(t, "flags")) return List.of("Memory.bits(" + value + ")");
        List<String> out = new ArrayList<>();
        // (So that what makes the value is only done once.)
        String own = fresh("v");
        code.append(indent).append(names.type(t)).append(" ").append(own).append(" = ").append(value).append(";\n");
        if (!oneOf(t)) {
            for (int i = 0; i < parts(t).size(); i++) out.addAll(lower(parts(t).get(i), part(t, i, own), code, indent));
            return out;
        }
        List<String> flat = flat(t);
        String stem = fresh("f");
        for (int i = 0; i < flat.size(); i++) {
            code.append(indent).append(flat.get(i)).append(" ").append(stem).append("p").append(i).append(" = 0;\n");
            out.add(stem + "p" + i);
        }
        List<Type> cases = cases(t);
        if (!t.is("option")) code.append(indent).append(out.get(0)).append(" = ").append(own).append(".tag;\n");
        for (int i = 0; i < cases.size(); i++) {
            Type p = cases.get(i);
            if (p == null) continue;
            code.append(indent).append("if (").append(own).append(t.is("option") ? " != null" : ".tag == " + i).append(") {\n");
            String held = t.is("option") ? own : "(" + names.boxed(p) + ") " + own + ".held";
            if (t.is("option")) code.append(indent).append("    ").append(out.get(0)).append(" = 1;\n");
            else if (!plain(p) || p.is("string")) held = "(" + held + ")";
            List<String> numbers = lower(p, held, code, indent + "    "), kinds = flat(p);
            for (int k = 0; k < numbers.size(); k++) {
                code.append(indent).append("    ").append(out.get(k + 1)).append(" = ").append(joined(numbers.get(k), kinds.get(k), flat.get(k + 1))).append(";\n");
            }
            code.append(indent).append("}\n");
        }
        return out;
    }
}
