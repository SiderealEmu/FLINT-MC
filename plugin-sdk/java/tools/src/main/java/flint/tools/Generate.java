package flint.tools;

import flint.tools.Api.Function;
import flint.tools.Api.Member;
import flint.tools.Api.Named;
import flint.tools.Api.Type;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;

/**
 * Makes the Java classes of the plugin API from {@code flint.wit}: a class for each type, {@code Server} with
 * all a plugin can ask for, {@code Events} with all it is told, and what brings both across.
 *
 * <p>Arguments: {@code flint.wit}, {@code defaults.json} and the folder the classes go to.
 */
public final class Generate {
    /** The numbers of players and other entities: these take the player or the entity as well. */
    private static final Set<String> ENTITIES =
        Set.of("attacker", "entity", "id", "ignore", "only", "owner", "player", "shooter", "target", "vehicle", "viewer", "who");
    /** What the SDK does with an event itself, before the plugin is told (in {@code Inner}). */
    private static final Set<String> FIRST = Set.of(
        "on-command", "on-complete", "on-timer", "on-form-response", "on-place-found", "on-http-response", "on-job-done", "on-quit", "on-word",
        "on-menu-click", "on-menu-close");
    /** These the SDK has in its own way: `ServerError`, and methods that return nothing. */
    private static final Set<String> OWN = Set.of("error", "heard");
    /** More numbers than these are handed over in memory. */
    private static final int MOST = 16;
    private static final Object MISSING = new Object();

    private final Api api;
    private final Map<String, Object> defaults;
    private final Names names;
    private final Abi abi;
    private final Set<String> given;
    /** What classes have besides. */
    private final Path more;
    private final Path folder;

    private Generate(Api api, Map<String, Object> defaults, Path more, Path folder) {
        this.api = api;
        this.defaults = defaults;
        this.more = more;
        this.folder = folder;
        names = new Names(api);
        abi = new Abi(api, names);
        given = api.given();
    }

    @SuppressWarnings("unchecked")
    public static void main(String[] args) throws IOException {
        Api api = Api.read(Files.readString(Path.of(args[0])));
        Path folder = Path.of(args[3], "flint");
        Files.createDirectories(folder);
        try (var old = Files.list(folder)) {
            for (Path file : old.toList()) Files.delete(file);
        }
        new Generate(api, (Map<String, Object>) Json.read(Files.readString(Path.of(args[1]))), Path.of(args[2]), folder).all();
    }

    private void all() throws IOException {
        for (Named named : api.types.values()) {
            if (OWN.contains(named.name())) continue;
            String name = Names.pascal(named.name()), made = named(named);
            Path more = this.more.resolve(name + ".java");
            // (Before the brace that ends the class.)
            write(name, Files.exists(more) ? made.substring(0, made.length() - 2) + "\n" + Files.readString(more).replace("\r\n", "\n") + "}\n" : made);
        }
        Files.writeString(folder.resolveSibling("layout.txt"), String.join("", api.types.values().stream().map(n -> abi.layout(new Type("named", n.name(), List.of())) + "\n").toList()));
        write("Server", server());
        write("Events", events());
        write("Exports", exports());
        // (Last: by now it is known what is needed.)
        write("Codec", "/** Brings values into the memory shared with the server and back. */\n@SuppressWarnings({\"unchecked\", \"cast\"})\nfinal class Codec {\n" + abi.methods() + "}\n");
        write("Version", "/** The plugin API these classes were made from. */\npublic final class Version {\n    public static final String API = \"" + api.version + "\";\n\n    private Version() {}\n}\n");
    }

    private void write(String name, String text) throws IOException {
        Files.writeString(folder.resolve(name + ".java"), "// Made from flint.wit when the SDK is built: do not change it here.\npackage flint;\n\n" + text);
    }

    // ----- comments -----

    /** The comment of something in {@code flint.wit} as Javadoc. */
    static String doc(List<String> lines, String indent, String... more) {
        List<String> all = new ArrayList<>(lines.stream().filter(l -> !l.startsWith("@older:") && !l.startsWith("@was:") && !l.startsWith("-----")).toList());
        while (!all.isEmpty() && all.get(0).isEmpty()) all.remove(0);
        while (!all.isEmpty() && all.get(all.size() - 1).isEmpty()) all.remove(all.size() - 1);
        StringBuilder out = new StringBuilder();
        String text = String.join("\n", all).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("@", "&#64;").replace("*/", "*&#47;").replace("\\u", "&#92;u");
        text = text.replaceAll("`([^`]*)`", "<code>$1</code>").replace("\n\n", "\n\n<p>");
        List<String> body = new ArrayList<>(text.isEmpty() ? List.of() : List.of(text.split("\n", -1)));
        body.addAll(List.of(more));
        if (body.isEmpty()) return "";
        if (body.size() == 1) return indent + "/** " + body.get(0) + " */\n";
        out.append(indent).append("/**\n");
        for (String line : body) out.append(indent).append(line.isEmpty() ? " *" : " * " + line).append("\n");
        return out.append(indent).append(" */\n").toString();
    }

    // ----- the types -----

    private String named(Named named) {
        String name = Names.pascal(named.name());
        StringBuilder out = new StringBuilder(doc(named.doc(), ""));
        switch (named.kind()) {
            case "enum", "flags" -> {
                out.append("public enum ").append(name).append(" {\n");
                for (Member m : named.members()) out.append(doc(m.doc(), "    ")).append("    ").append(Names.capitals(m.name())).append(",\n");
                out.append("    ;\n\n    static final ").append(name).append("[] ALL = values();\n}\n");
            }
            case "variant" -> variant(named, name, out);
            default -> record(named, name, out);
        }
        return out.toString();
    }

    private void variant(Named named, String name, StringBuilder out) {
        out.append("public class ").append(name).append(" extends Variant {\n");
        out.append("    private ").append(name).append("(int tag, String called, Object held) {\n        super(tag, called, held);\n    }\n\n");
        List<Member> cases = named.members();
        for (int i = 0; i < cases.size(); i++) {
            Member m = cases.get(i);
            String own = Names.pascal(m.name()), camel = Names.camel(m.name());
            if (m.type() == null) {
                out.append(doc(m.doc(), "    "));
                out.append("    public static final ").append(name).append(" ").append(Names.capitals(m.name())).append(" = new ").append(name).append("(").append(i).append(", \"").append(m.name()).append("\", null);\n\n");
                continue;
            }
            String type = names.type(m.type()), boxed = names.boxed(m.type());
            out.append(doc(m.doc(), "    "));
            out.append("    public static ").append(name).append(" ").append(camel).append("(").append(type).append(" value) {\n        return new ").append(own).append("(value);\n    }\n\n");
            out.append("    /** What it holds if it is {@link ").append(own).append("}, or null. */\n");
            out.append("    ").append(unchecked(boxed)).append("public ").append(boxed).append(" ").append(camel).append("() {\n        return tag == ").append(i).append(" ? (").append(boxed).append(") held : null;\n    }\n\n");
            out.append(doc(m.doc(), "    "));
            out.append("    public static final class ").append(own).append(" extends ").append(name).append(" {\n");
            out.append("        private ").append(own).append("(").append(type).append(" value) {\n            super(").append(i).append(", \"").append(m.name()).append("\", value);\n        }\n\n");
            out.append("        ").append(unchecked(boxed)).append("public ").append(type).append(" value() {\n            return (").append(boxed).append(") held;\n        }\n    }\n\n");
        }
        out.setLength(out.length() - 1);
        out.append("}\n");
    }

    private static String unchecked(String type) {
        return type.contains("<") ? "@SuppressWarnings(\"unchecked\")\n    " : "";
    }

    /** What a field is when it is left out, as {@code defaults.json} says it; {@link #MISSING} if it has to be given. */
    @SuppressWarnings("unchecked")
    private Object left(Named record, Member field) {
        Map<String, Object> own = (Map<String, Object>) defaults.getOrDefault(record.name(), Map.of());
        if (own.containsKey(field.name())) return own.get(field.name());
        Type t = field.type();
        if (t.is("option")) return null;
        // (A picture, a file, pixels: nothing that is empty unless one says so.)
        if (t.is("list")) return t.first().kind().matches("[usf]\\d+") ? MISSING : List.of();
        if (t.is("bool")) return false;
        if (api.is(t, "flags")) return List.of();
        // A field that came later says what it is to plugins from before it.
        for (String line : field.doc()) {
            int at = line.indexOf("@older: ");
            String older = at < 0 ? "" : line.substring(at + 8);
            if (at >= 0 && !older.contains(" ")) return older.matches("-?[\\d.]+") ? Double.valueOf(older) : older;
        }
        return MISSING;
    }

    /** A value of {@code defaults.json} as Java writes it. */
    @SuppressWarnings("unchecked")
    private String said(Type t, Object value) {
        if (value == null) return "null";
        if (t.is("option")) return said(t.first(), value);
        return switch (t.kind()) {
            case "bool" -> value.toString();
            case "f32" -> value + "f";
            case "f64" -> value.toString();
            case "u64", "s64" -> ((Double) value).longValue() + "L";
            case "string" -> "\"" + value + "\"";
            case "list" -> {
                List<String> of = ((List<Object>) value).stream().map(v -> said(t.first(), v)).toList();
                String array = Names.ARRAYS.get(t.first().kind());
                yield array != null ? "new " + array + " {" + String.join(", ", of) + "}" : "java.util.List.of(" + String.join(", ", of) + ")";
            }
            case "tuple" -> {
                List<String> of = new ArrayList<>();
                for (int i = 0; i < t.of().size(); i++) of.add(said(t.of().get(i), ((List<Object>) value).get(i)));
                yield "new " + Names.TUPLES[of.size()] + "<>(" + String.join(", ", of) + ")";
            }
            case "named" -> {
                Named named = api.named(t);
                String name = "flint." + Names.pascal(t.name());
                if (value instanceof List<?> flags) yield "java.util.Set.of(" + String.join(", ", flags.stream().map(flag -> name + "." + Names.capitals(flag.toString())).toList()) + ")";
                if (!(value instanceof Map<?, ?> fields)) yield name + "." + Names.capitals(value.toString());
                List<String> needed = new ArrayList<>();
                for (Member m : named.members()) {
                    if (left(named, m) == MISSING) needed.add(said(m.type(), fields.get(m.name())));
                }
                yield "new " + name + "(" + String.join(", ", needed) + ")";
            }
            default -> String.valueOf(((Double) value).longValue());
        };
    }

    private void record(Named named, String name, StringBuilder out) {
        boolean told = !given.contains(named.name()), entity = named.name().equals("player") || named.name().equals("entity");
        out.append("public final class ").append(name).append(entity ? " implements HasId {\n" : " {\n");
        List<Member> fields = named.members(), needed = new ArrayList<>();
        StringBuilder start = new StringBuilder();
        for (Member m : fields) {
            out.append("    ").append(names.type(m.type())).append(" ").append(Names.camel(m.name())).append(";\n");
            Object left = left(named, m);
            String own = Names.camel(m.name());
            if (left == MISSING) needed.add(m);
            String value = left == MISSING ? own : left instanceof Map<?, ?> same && same.containsKey("same-as") ? Names.camel((String) same.get("same-as")) : said(m.type(), left);
            // (What Java starts with anyway.)
            if (!Set.of("null", "false", "0", "0.0", "0.0f", "0L").contains(value)) start.append("        this.").append(own).append(" = ").append(value).append(";\n");
        }
        out.append("\n    ").append(name).append("(Memory raw) {}\n\n");
        if (!told) {
            out.append("    public ").append(name).append("(").append(String.join(", ", needed.stream().map(m -> names.type(m.type()) + " " + Names.camel(m.name())).toList())).append(") {\n");
            out.append(start).append("    }\n\n");
        }
        for (Member m : fields) {
            String own = Names.camel(m.name()), type = names.type(m.type());
            out.append(doc(m.doc(), "    "));
            out.append("    public ").append(type).append(" ").append(own).append("() {\n        return ").append(own).append(";\n    }\n\n");
            if (!told) withers(name, m, own, type, out);
        }
        if (!told) {
            out.append("    private ").append(name).append(" copy() {\n        ").append(name).append(" made = new ").append(name).append("((Memory) null);\n");
            fields.forEach(m -> out.append("        made.").append(Names.camel(m.name())).append(" = ").append(Names.camel(m.name())).append(";\n"));
            out.append("        return made;\n    }\n\n");
        }
        if (entity) methods(named, out);
        // What every value has.
        List<String> same = new ArrayList<>(), hash = new ArrayList<>(), text = new ArrayList<>();
        for (Member m : fields) {
            String own = Names.camel(m.name()), type = names.type(m.type());
            boolean array = type.endsWith("[]");
            same.add(array ? "java.util.Arrays.equals(" + own + ", o." + own + ")" : "java.util.Objects.equals(" + own + ", o." + own + ")");
            hash.add(array ? "java.util.Arrays.hashCode(" + own + ")" : "java.util.Objects.hashCode(" + own + ")");
            text.add("\"" + m.name() + "=\" + " + (type.equals("byte[]") ? "(" + own + " == null ? 0 : " + own + ".length) + \" bytes\"" : array ? "java.util.Arrays.toString(" + own + ")" : own));
        }
        if (entity) {
            // (However they were when each of the two was made: `playing.contains(player)`.)
            same = List.of("uuid.equals(o.uuid)");
            hash = List.of("uuid.hashCode()");
            out.append("    /** Whether it is the same ").append(named.name()).append(", however they were when each was made. */\n");
        }
        out.append("    @Override\n    public boolean equals(Object other) {\n        return other instanceof ").append(name).append(" o\n            && ").append(String.join("\n            && ", same)).append(";\n    }\n\n");
        out.append("    @Override\n    public int hashCode() {\n        int hash = 0;\n");
        hash.forEach(h -> out.append("        hash = hash * 31 + ").append(h).append(";\n"));
        out.append("        return hash;\n    }\n\n    @Override\n    public String toString() {\n        return \"").append(name).append("[\" + ").append(String.join("\n            + \", \" + ", text)).append(" + \"]\";\n    }\n}\n");
    }

    /** `withCount(3)`: the same with another value for one field. */
    private void withers(String name, Member m, String own, String type, StringBuilder out) {
        Consumer<String[]> one = a -> out.append(doc(m.doc(), "    ")).append("    public ").append(name).append(" with").append(Names.pascal(m.name())).append("(").append(a[0]).append(" ").append(own)
            .append(") {\n        ").append(name).append(" made = copy();\n        made.").append(own).append(" = ").append(a[1]).append(";\n        return made;\n    }\n\n");
        one.accept(new String[] {type, own});
        Type t = m.type(), held = t.is("option") ? t.first() : t;
        if (t.is("list") && !type.endsWith("[]") && !names.type(t.first()).contains("<")) one.accept(new String[] {names.boxed(t.first()) + "...", "java.util.List.of(" + own + ")"});
        if (api.is(held, "flags")) one.accept(new String[] {"flint." + Names.pascal(held.name()) + "...", "java.util.Set.of(" + own + ")"});
        // What says by itself which case of a variant it is: `withBehaviour(new FoodSpec(2, 0.4f))`.
        if (api.is(held, "variant")) {
            List<Member> cases = api.named(held).members();
            for (Member c : cases) {
                if (c.type() == null || !api.is(c.type(), "record") || cases.stream().filter(o -> c.type().equals(o.type())).count() > 1) continue;
                one.accept(new String[] {names.type(c.type()), "flint." + Names.pascal(held.name()) + "." + Names.camel(c.name()) + "(" + own + ")"});
            }
        }
    }

    // ----- what a plugin can ask for -----

    /**
     * One way to call a function: what is taken, what is handed on to the way that takes numbers, and what is
     * said of that which is as usual.
     */
    private record Way(List<String> taken, List<String> handed, List<String> usual) {
        String[] told() {
            return usual.isEmpty() ? new String[0] : new String[] {"", "<p>As usual: " + String.join(", ", usual) + "."};
        }
    }

    private boolean isEntity(Member p) {
        Type t = p.type().is("option") ? p.type().first() : p.type();
        return t.is("s32") && (ENTITIES.contains(p.name()) || p.name().equals("by") && p.type().is("option"));
    }

    /** Whether it is those that something is for, however many, and nobody named is everybody. */
    private static boolean areEntities(Member p) {
        return p.name().equals("only") && p.type().is("option") && p.type().first().is("list") && p.type().first().first().is("s32");
    }

    /** A parameter of a call, as Java writes it. */
    private String taken(Member p) {
        return (areEntities(p) ? "int..." : names.type(p.type())) + " " + Names.camel(p.name());
    }

    /** What becomes of a call that was for a player or an entity that is not there: nothing, if {@code defaults.json} says so. */
    @SuppressWarnings("unchecked")
    private boolean goneIsNothing(Function f) {
        return ((List<Object>) ((Map<String, Object>) defaults.get("gone-is-nothing")).get("calls")).contains(f.name());
    }

    /** The Java type of what a call gives back. */
    private String gives(Function f) {
        if (f.onlyDone()) return "boolean";
        Type result = f.result() != null && f.result().is("result") ? f.result().first() : f.result();
        if (result == null) return "void";
        return goneIsNothing(f) && !result.is("bool") ? names.boxed(result) : names.type(result);
    }

    private boolean canGo(Type t) {
        return t.is("option") || t.is("bool") || t.is("list") && !t.first().kind().matches("[usf]\\d+");
    }

    /** What a value of a call is when it is left out at its end, if {@code defaults.json} says it. */
    @SuppressWarnings("unchecked")
    private Object usual(Function f, Member p) {
        Map<String, Object> calls = (Map<String, Object>) defaults.getOrDefault("calls", Map.of());
        return ((Map<String, Object>) calls.getOrDefault(f.name(), Map.of())).getOrDefault(p.name(), MISSING);
    }

    /** The ways to call a function besides the one with everything. */
    private List<Way> ways(Function f, boolean method) {
        List<Member> params = f.params();
        int fewest = params.size();
        while (fewest > 0 && canGo(params.get(fewest - 1).type())) fewest--;
        // With everything, and without more and more of what is nothing or as usual.
        List<Integer> lengths = new ArrayList<>();
        for (int n = params.size(); n >= fewest; n--) lengths.add(n);
        while (fewest > 0 && (canGo(params.get(fewest - 1).type()) || usual(f, params.get(fewest - 1)) != MISSING)) lengths.add(--fewest);
        boolean entities = params.stream().anyMatch(this::isEntity), many = params.stream().anyMatch(Generate::areEntities);
        List<Way> out = new ArrayList<>();
        // By their numbers, by themselves, and as a list.
        for (int how = 0; how < (many ? 3 : entities ? 2 : 1); how++) {
            boolean ids = how == 0;
            for (int n : lengths) {
                List<String> taken = new ArrayList<>(), handed = new ArrayList<>(), left = new ArrayList<>();
                for (int i = 0; i < params.size(); i++) {
                    Member p = params.get(i);
                    String own = Names.camel(p.name());
                    if (i >= n && usual(f, p) != MISSING) left.add(own + " " + said(p.type(), usual(f, p)).replace("java.util.", "").replace("flint.", ""));
                    if (i == 0 && method) {
                        handed.add("id()");
                    } else if (i >= n) {
                        handed.add(usual(f, p) != MISSING && !canGo(p.type()) ? said(p.type(), usual(f, p)) : p.type().is("bool") ? "false" : p.type().is("list") ? "java.util.List.of()" : isEntity(p) ? "(Integer) null" : areEntities(p) ? "(int[]) null" : "null");
                    } else if (!ids && areEntities(p)) {
                        taken.add((how == 1 ? "HasId... " : "java.util.Collection<? extends HasId> ") + own);
                        handed.add("Memory.ids(" + own + ")");
                    } else if (!ids && isEntity(p)) {
                        taken.add("HasId " + own);
                        handed.add(p.type().is("option") ? own + " == null ? null : (Integer) " + own + ".id()" : own + ".id()");
                    } else {
                        taken.add(taken(p));
                        handed.add(own);
                    }
                }
                boolean known = out.stream().anyMatch(w -> kinds(w).equals(kinds(new Way(taken, handed, left))));
                if (!known) out.add(new Way(taken, handed, left));
            }
        }
        // (The first of a function is the one with everything, which `server` writes itself.)
        return method ? out : out.subList(1, out.size());
    }

    private static List<String> kinds(Way w) {
        return w.taken().stream().map(t -> t.substring(0, t.lastIndexOf(' '))).toList();
    }

    /** What the server can do with a player or an entity, as methods of it. */
    private void methods(Named named, StringBuilder out) {
        Set<String> firsts = named.name().equals("player") ? Set.of("player", "entity", "id") : Set.of("entity", "id");
        for (Function f : api.functions) {
            if (f.params().isEmpty() || !f.params().get(0).type().is("s32") || !firsts.contains(f.params().get(0).name())) continue;
            // (A job, a timer or a line has a number that is called `id`, too.)
            if (f.params().get(0).name().equals("id") && !f.name().contains("entity")) continue;
            String name = Names.camel(f.name());
            for (Way w : ways(f, true)) {
                if (w.taken().isEmpty() && named.members().stream().anyMatch(m -> Names.camel(m.name()).equals(name))) continue;
                String gives = gives(f), called = (gives.equals("void") ? "" : "return ") + "Server." + name + "(" + String.join(", ", w.handed()) + ");\n    }\n\n";
                out.append(doc(f.doc(), "    ", w.told())).append("    public ").append(gives).append(" ").append(name).append("(").append(String.join(", ", w.taken())).append(") {\n        ").append(called);
                if (f.was() != null) out.append(renamed(name)).append("    public ").append(gives).append(" ").append(Names.camel(f.was())).append("(").append(String.join(", ", w.taken())).append(") {\n        ").append(called);
            }
        }
    }

    /** What stands before the name that a call had once. */
    private static String renamed(String name) {
        return "    /** @deprecated It is called {@code " + name + "} now. */\n    @Deprecated\n";
    }

    private String server() {
        StringBuilder out = new StringBuilder("/** Everything a plugin can ask the server for. What cannot be done throws a {@link ServerError} that says why. */\n@SuppressWarnings(\"cast\")\npublic final class Server {\n    private Server() {}\n\n");
        StringBuilder raw = new StringBuilder();
        for (Function f : api.functions) {
            String name = Names.camel(f.name()), result = gives(f);
            List<String> taken = f.params().stream().map(this::taken).toList();
            out.append(doc(f.doc(), "    ")).append("    public static ").append(result).append(" ").append(name).append("(").append(String.join(", ", taken)).append(") {\n");
            call(f, name, out, raw);
            out.append("    }\n\n");
            List<Way> ways = ways(f, false);
            if (f.was() != null) {
                List<Way> all = new ArrayList<>(List.of(new Way(taken, f.params().stream().map(p -> Names.camel(p.name())).toList(), List.of())));
                all.addAll(ways);
                for (Way w : all) {
                    out.append(renamed(name)).append("    public static ").append(result).append(" ").append(Names.camel(f.was())).append("(").append(String.join(", ", w.taken())).append(") {\n        ")
                        .append(result.equals("void") ? "" : "return ").append(name).append("(").append(String.join(", ", w.handed())).append(");\n    }\n\n");
                }
            }
            for (Way w : ways) {
                out.append(doc(f.doc(), "    ", w.told())).append("    public static ").append(result).append(" ").append(name).append("(").append(String.join(", ", w.taken())).append(") {\n        ")
                    .append(result.equals("void") ? "" : "return ").append(name).append("(").append(String.join(", ", w.handed())).append(");\n    }\n\n");
            }
        }
        out.append("    /** The functions as the server has them. */\n    private static final class Raw {\n").append(raw).append("    }\n}\n");
        return out.toString();
    }

    private void call(Function f, String name, StringBuilder out, StringBuilder raw) {
        List<Type> types = f.params().stream().map(Member::type).toList();
        List<String> flat = abi.flat(types), numbers = new ArrayList<>();
        out.append("        long mark_ = Memory.mark();\n");
        if (flat.size() > MOST) {
            Type all = new Type("tuple", "", types);
            int at = 0;
            StringBuilder puts = new StringBuilder();
            for (Member p : f.params()) {
                int align = abi.align(p.type());
                at = (at + align - 1) / align * align;
                puts.append("        ").append(abi.store(p.type(), "given_ + " + at, Names.camel(p.name()))).append("\n");
                at += abi.size(p.type());
            }
            out.append("        int given_ = Memory.alloc(").append(abi.size(all)).append(", ").append(abi.align(all)).append(");\n").append(puts);
            flat = List.of("int");
            numbers.add("given_");
        } else {
            for (Member p : f.params()) numbers.addAll(abi.lower(p.type(), Names.camel(p.name()), out, "        "));
        }
        List<String> back = f.result() == null ? List.of() : abi.flat(f.result()), kinds = new ArrayList<>(flat);
        String raws = back.isEmpty() ? "void" : back.get(0);
        if (back.size() > 1) {
            out.append("        int back_ = Memory.alloc(").append(abi.size(f.result())).append(", ").append(abi.align(f.result())).append(");\n");
            kinds.add("int");
            numbers.add("back_");
            raws = "void";
        }
        List<String> taken = new ArrayList<>();
        for (int i = 0; i < kinds.size(); i++) taken.add(kinds.get(i) + " a" + i);
        raw.append("        @org.teavm.interop.Import(module = \"flint:plugin/server@").append(api.version).append("\", name = \"").append(f.name()).append("\")\n        static native ").append(raws).append(" ").append(name).append("(").append(String.join(", ", taken)).append(");\n\n");
        String calls = "Raw." + name + "(" + String.join(", ", numbers) + ")";
        out.append("        ").append(raws.equals("void") ? "" : raws + " got_ = ").append(calls).append(";\n");
        Type result = f.result();
        if (result != null && result.is("result")) {
            int inside = Math.max(result.first() == null ? 1 : abi.align(result.first()), 4);
            String error = "(back_ + " + inside + ", mark_)";
            out.append("        if (Memory.u8(back_) != 0) ");
            if (f.onlyDone()) {
                out.append("return Memory.gone").append(error).append(";\n        Memory.release(mark_);\n        return true;\n");
                return;
            }
            if (!goneIsNothing(f)) {
                out.append("throw Memory.error").append(error).append(";\n");
            } else if (result.first().is("bool")) {
                out.append("return Memory.gone").append(error).append(";\n");
            } else {
                out.append("{\n            Memory.gone").append(error).append(";\n            return null;\n        }\n");
            }
            out.append("        ").append(names.type(result.first())).append(" result_ = ").append(abi.load(result.first(), "back_ + " + inside)).append(";\n");
        } else if (result != null) {
            out.append("        ").append(names.type(result)).append(" result_ = ").append(back.size() > 1 ? abi.load(result, "back_") : abi.lift(result, List.of("got_"))).append(";\n");
        }
        out.append("        Memory.release(mark_);\n");
        if (result != null) out.append("        return result_;\n");
    }

    // ----- what a plugin is told -----

    private String ignored(Type t) {
        if (t.is("option")) return "null";
        return "flint." + Names.pascal(t.name()) + ".UNHANDLED";
    }

    /** The answer that lets an event go on as if the plugin were not there, and has the next one told as well. */
    private String allowed(Type t) {
        if (t.is("option")) return ignored(t);
        for (String word : List.of("allow", "pass")) {
            if (api.named(t).members().stream().anyMatch(m -> m.name().equals(word) && m.type() == null)) return "flint." + Names.pascal(t.name()) + "." + Names.capitals(word);
        }
        return ignored(t);
    }

    private String events() {
        StringBuilder out = new StringBuilder("/** All that a plugin can be told of. A plugin has the methods it wants. */\npublic abstract class Events {\n");
        for (Function e : api.events) {
            List<String> taken = e.params().stream().map(p -> names.type(p.type()) + " " + Names.camel(p.name())).toList();
            String result = e.onlyTold() ? "void" : names.type(e.result());
            out.append(doc(e.doc(), "    ")).append("    public ").append(result).append(" ").append(Names.camel(e.name())).append("(").append(String.join(", ", taken)).append(") {\n");
            if (!e.onlyTold()) out.append("        return ").append(ignored(e.result())).append(";\n");
            out.append("    }\n\n");
        }
        out.setLength(out.length() - 1);
        return out.append("}\n").toString();
    }

    private String exports() {
        StringBuilder out = new StringBuilder("/** What the server calls. */\nfinal class Exports {\n    static void begin() {}\n\n");
        List<Function> idle = new ArrayList<>();
        String world = "flint:plugin/events@" + api.version + "#";
        for (Function e : api.events) {
            String name = Names.camel(e.name());
            List<Type> types = e.params().stream().map(Member::type).toList();
            List<String> flat = abi.flat(types), taken = new ArrayList<>(), values = new ArrayList<>();
            boolean inMemory = flat.size() > MOST;
            if (inMemory) flat = List.of("int");
            for (int i = 0; i < flat.size(); i++) taken.add(flat.get(i) + " a" + i);
            List<String> back = abi.flat(e.result());
            String raws = back.size() > 1 ? "int" : back.get(0);
            out.append("    @org.teavm.interop.Export(name = \"").append(world).append(e.name()).append("\")\n    static ").append(raws).append(" ").append(name).append("(").append(String.join(", ", taken)).append(") {\n");
            int at = 0;
            for (Member p : e.params()) {
                String value;
                if (inMemory) {
                    int align = abi.align(p.type());
                    at = (at + align - 1) / align * align;
                    value = abi.load(p.type(), "a0 + " + at);
                    at += abi.size(p.type());
                } else {
                    List<String> own = new ArrayList<>();
                    for (int n = abi.flat(p.type()).size(); n > 0; n--) own.add("a" + at++);
                    value = abi.lift(p.type(), own);
                }
                String own = Names.camel(p.name());
                values.add(own);
                out.append("        ").append(names.type(p.type())).append(" ").append(own).append(" = ").append(value).append(";\n");
            }
            out.append("        Memory.reset();\n");
            if (!FIRST.contains(e.name())) idle.add(e);
            String given = String.join(", ", values);
            if (e.onlyTold()) {
                // (What the SDK waited for itself is not told to the plugin.)
                out.append("        try {\n            ").append(FIRST.contains(e.name()) ? "if (!Inner." + name + "(" + given + ")) " : "").append("Inner.plugin().").append(name).append("(").append(given)
                    .append(");\n        } catch (Throwable t) {\n            Inner.failed(\"").append(name).append("\", t);\n        }\n        return 1;\n    }\n\n");
                continue;
            }
            String result = names.type(e.result());
            out.append("        ").append(result).append(" answer;\n        try {\n");
            if (FIRST.contains(e.name())) {
                out.append("            answer = Inner.").append(name).append("(").append(given).append(");\n            if (answer == null) answer = Inner.plugin().").append(name).append("(").append(given).append(");\n");
                // (Not "unhandled": the next one may well be for the SDK.)
                if (!ignored(e.result()).equals("null")) out.append("            if (answer == ").append(ignored(e.result())).append(") answer = ").append(allowed(e.result())).append(";\n");
            } else {
                out.append("            answer = Inner.plugin().").append(name).append("(").append(given).append(");\n");
            }
            if (!ignored(e.result()).equals("null")) out.append("            if (answer == null) answer = ").append(allowed(e.result())).append(";\n");
            // (Work for somebody else says to them what went wrong.)
            if (e.result().name().equals("job-end") || e.result().name().equals("chunk-outcome")) {
                out.append("        } catch (Throwable t) {\n            answer = ").append(names.type(e.result())).append(".failed(Trace.of(t));\n        }\n");
            } else {
                out.append("        } catch (Throwable t) {\n            Inner.failed(\"").append(name).append("\", t);\n            answer = ").append(allowed(e.result())).append(";\n        }\n");
            }
            back(e.result(), back, out);
            out.append("    }\n\n");
        }
        // For the build: what an event is that the plugin has no method for. (Then nothing has to be brought across.)
        for (Function e : idle) {
            List<String> back = abi.flat(e.result());
            out.append("    static int ").append(Names.camel(e.name())).append("Unhandled() {\n");
            if (e.onlyTold()) {
                out.append("        return 0;\n");
            } else if (back.size() == 1) {
                out.append("        return ").append(ignored(e.result())).append(".ordinal();\n");
            } else {
                out.append("        Memory.reset();\n        int back = Memory.alloc(").append(abi.size(e.result())).append(", ").append(abi.align(e.result())).append(");\n        Memory.put8(back, ")
                    .append(e.result().is("option") ? "0" : ignored(e.result()) + ".tag").append(");\n        return back;\n");
            }
            out.append("    }\n\n");
        }
        for (String name : List.of("info", "content")) {
            Type t = new Type("named", name.equals("info") ? "plugin-info" : "content", List.of());
            out.append("    @org.teavm.interop.Export(name = \"").append(name).append("\")\n    static int ").append(name).append("() {\n        Memory.reset();\n        ").append(names.type(t)).append(" answer = Inner.").append(name).append("();\n");
            back(t, List.of("int", "int"), out);
            out.append("    }\n\n");
        }
        out.setLength(out.length() - 1);
        return out.append("}\n").toString();
    }

    /** Hands an answer back: as the number it is, or as where it is in memory. */
    private void back(Type t, List<String> flat, StringBuilder out) {
        if (flat.size() == 1) {
            List<String> numbers = abi.lower(t, "answer", out, "        ");
            out.append("        return ").append(numbers.get(0)).append(";\n");
            return;
        }
        out.append("        int back = Memory.alloc(").append(abi.size(t)).append(", ").append(abi.align(t)).append(");\n        ").append(abi.store(t, "back", "answer")).append("\n        return back;\n");
    }
}
