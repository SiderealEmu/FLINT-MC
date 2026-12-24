package flint.tools;

import flint.tools.Api.Type;
import java.util.Map;
import java.util.Set;

/** How Java names what {@code flint.wit} has: {@code block-pos} is {@code BlockPos}, {@code main-hand} is {@code MAIN_HAND}. */
final class Names {
    static final Map<String, String> PRIMITIVES = Map.ofEntries(
        Map.entry("bool", "boolean"), Map.entry("char", "char"), Map.entry("f32", "float"), Map.entry("f64", "double"),
        Map.entry("u8", "int"), Map.entry("s8", "int"), Map.entry("u16", "int"), Map.entry("s16", "int"),
        Map.entry("u32", "int"), Map.entry("s32", "int"), Map.entry("u64", "long"), Map.entry("s64", "long"));
    /** Lists of these are arrays. */
    static final Map<String, String> ARRAYS = Map.of("u8", "byte[]", "u16", "int[]", "u32", "int[]", "s32", "int[]");
    static final String[] TUPLES = {null, null, "Pair", "Triple"};
    static final String[] PARTS = {"first", "second", "third"};
    private static final Map<String, String> BOXES = Map.of("boolean", "Boolean", "char", "Character", "float", "Float", "double", "Double", "int", "Integer", "long", "Long");
    private static final Set<String> KEPT = Set.of(
        "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do", "double", "else", "enum",
        "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import", "instanceof", "int", "interface", "long", "native", "new",
        "package", "private", "protected", "public", "return", "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws",
        "transient", "try", "void", "volatile", "while", "true", "false", "null",
        // (What every object has.)
        "getClass", "hashCode", "notify", "notifyAll", "toString", "wait", "clone", "finalize", "equals");

    static String pascal(String name) {
        StringBuilder out = new StringBuilder();
        for (String word : name.split("-")) out.append(Character.toUpperCase(word.charAt(0))).append(word, 1, word.length());
        return out.toString();
    }

    static String camel(String name) {
        String own = pascal(name);
        own = Character.toLowerCase(own.charAt(0)) + own.substring(1);
        return KEPT.contains(own) ? own + "_" : own;
    }

    static String capitals(String name) {
        return name.replace('-', '_').toUpperCase(java.util.Locale.ROOT);
    }

    /** The type as Java writes it. */
    String type(Type t) {
        String plain = PRIMITIVES.get(t.kind());
        if (plain != null) return plain;
        return switch (t.kind()) {
            case "string" -> "String";
            // (Within a type that has a case of the same name, the case would be meant.)
            case "named" -> flagged(t) ? "java.util.Set<flint." + pascal(t.name()) + ">" : "flint." + pascal(t.name());
            case "option" -> boxed(t.first());
            case "list" -> {
                String array = ARRAYS.get(t.first().kind());
                yield array != null ? array : "java.util.List<" + boxed(t.first()) + ">";
            }
            case "tuple" -> TUPLES[t.of().size()] + "<" + String.join(", ", t.of().stream().map(this::boxed).toList()) + ">";
            case "result" -> "Result<" + boxed(t.first()) + ">";
            default -> throw new IllegalStateException("flint.wit: " + t.kind() + " is not known here");
        };
    }

    private final Api api;

    Names(Api api) {
        this.api = api;
    }

    private boolean flagged(Type t) {
        return api.is(t, "flags");
    }

    String boxed(Type t) {
        if (t == null) return "Void";
        String own = type(t);
        return BOXES.getOrDefault(own, own);
    }
}
