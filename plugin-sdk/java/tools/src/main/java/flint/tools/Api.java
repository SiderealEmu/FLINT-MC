package flint.tools;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The plugin API as {@code flint.wit} describes it: its types, functions and events with their comments.
 * Only what that file uses of the WIT language is known here.
 */
final class Api {
    /**
     * {@code string}, {@code bool}, {@code u8} and so on; {@code list} and {@code option} of one,
     * {@code tuple} of several, {@code result} of two (null for nothing), or {@code named}.
     */
    record Type(String kind, String name, List<Type> of) {
        Type(String kind) {
            this(kind, "", List.of());
        }

        Type first() {
            return of.get(0);
        }

        boolean is(String kind) {
            return this.kind.equals(kind);
        }
    }

    /** A field of a record, a case of a variant or an enum, a flag, or what a function takes. */
    record Member(String name, List<String> doc, Type type) {}

    /** A record, variant, enum or flags. */
    record Named(String kind, String name, List<String> doc, List<Member> members) {
        boolean is(String kind) {
            return this.kind.equals(kind);
        }
    }

    record Function(String name, List<String> doc, List<Member> params, Type result) {
        /** What it was called once, or null. */
        String was() {
            return doc.stream().filter(l -> l.startsWith("@was: ")).map(l -> l.substring(6)).findFirst().orElse(null);
        }

        /** Whether it can fail, and gives nothing else back. */
        boolean onlyDone() {
            return result != null && result.is("result") && result.first() == null;
        }

        /** Whether it is an event that nobody can call off, so that there is nothing to answer. */
        boolean onlyTold() {
            return result != null && result.is("named") && result.name().equals("heard");
        }
    }

    String version = "";
    final Map<String, Named> types = new LinkedHashMap<>();
    final List<Function> functions = new ArrayList<>();
    final List<Function> events = new ArrayList<>();

    Named named(Type t) {
        Named named = types.get(t.name());
        if (named == null) throw new IllegalStateException("flint.wit: there is no type " + t.name());
        return named;
    }

    boolean is(Type t, String kind) {
        return t != null && t.is("named") && named(t).is(kind);
    }

    static Api read(String text) {
        return new Reader(text).all();
    }

    private static final class Reader {
        static final Pattern TOKENS = Pattern.compile("//([^\\n]*)|->|%?[A-Za-z_][\\w-]*|\\d[\\w.]*|\\S");
        static final Pattern SIMPLE = Pattern.compile("[us](8|16|32|64)|f32|f64|bool|char|string");
        final List<String> tokens = new ArrayList<>();
        final List<Integer> lines = new ArrayList<>();
        int at;
        List<String> doc = new ArrayList<>();
        /** Types that an interface calls something else (`use types.{name-tag as player-name-tag}`). */
        final Map<String, String> others = new HashMap<>();
        final Api api = new Api();

        Reader(String text) {
            Matcher m = TOKENS.matcher(text);
            int line = 1, seen = 0;
            while (m.find()) {
                for (; seen < m.start(); seen++) if (text.charAt(seen) == '\n') line++;
                tokens.add(m.group());
                lines.add(line);
            }
        }

        /** The next token that is no comment. The {@code ///} lines before it are kept in {@code doc}. */
        String peek() {
            while (at < tokens.size()) {
                String token = tokens.get(at);
                if (!token.startsWith("//")) return token;
                if (token.startsWith("///")) doc.add(token.substring(3).strip());
                else doc.clear();
                at++;
            }
            return "";
        }

        String next() {
            String token = peek();
            at++;
            return token;
        }

        List<String> doc() {
            List<String> taken = doc;
            doc = new ArrayList<>();
            return taken;
        }

        IllegalStateException wrong(String wanted) {
            int i = Math.min(at, tokens.size()) - 1;
            return new IllegalStateException("flint.wit, line " + lines.get(i) + ": " + wanted + " expected, not \"" + tokens.get(i) + "\"");
        }

        void expect(String what) {
            if (!next().equals(what)) throw wrong("\"" + what + "\"");
        }

        boolean given(String what) {
            if (!peek().equals(what)) return false;
            at++;
            return true;
        }

        String name() {
            String name = next();
            return name.startsWith("%") ? name.substring(1) : name;
        }

        Type type() {
            String word = name();
            if (word.equals("_")) return null;
            if (!given("<")) return SIMPLE.matcher(word).matches() ? new Type(word) : new Type("named", others.getOrDefault(word, word), List.of());
            List<Type> of = new ArrayList<>();
            while (!given(">")) {
                of.add(type());
                given(",");
            }
            while (word.equals("result") && of.size() < 2) of.add(null);
            return new Type(word, "", of);
        }

        Function signature(String name, List<String> doc) {
            expect("(");
            List<Member> params = new ArrayList<>();
            while (!given(")")) {
                String param = name();
                expect(":");
                params.add(new Member(param, List.of(), type()));
                given(",");
            }
            return new Function(name, doc, params, given("->") ? type() : null);
        }

        /** What stands between { and }, one after another. */
        List<Member> members(String kind) {
            List<Member> out = new ArrayList<>();
            expect("{");
            while (!peek().equals("}")) {
                List<String> doc = doc();
                String name = name();
                Type type = null;
                if (kind.equals("record")) {
                    expect(":");
                    type = type();
                } else if (given("(")) {
                    type = type();
                    expect(")");
                }
                out.add(new Member(name, doc, type));
                given(",");
            }
            expect("}");
            return out;
        }

        void inside(List<Function> functions) {
            expect("{");
            while (!peek().equals("}")) {
                List<String> doc = doc();
                String word = name();
                switch (word) {
                    // (Every type is known by its name everywhere.)
                    case "use" -> {
                        String last = "";
                        for (String name = next(); !name.equals(";"); name = next()) {
                            if (name.equals("as")) others.put(peek(), last);
                            last = name;
                        }
                    }
                    case "record", "variant", "enum", "flags" -> {
                        String name = name();
                        api.types.put(name, new Named(word, name, doc, members(word)));
                    }
                    default -> {
                        expect(":");
                        expect("func");
                        functions.add(signature(word, doc));
                        expect(";");
                    }
                }
            }
            expect("}");
        }

        Api all() {
            expect("package");
            StringBuilder name = new StringBuilder();
            for (String word = next(); !word.equals(";"); word = next()) name.append(word);
            api.version = name.substring(name.indexOf("@") + 1);
            while (!peek().isEmpty()) {
                String word = next(), called = name();
                if (word.equals("world")) break;
                if (!word.equals("interface")) throw wrong("an interface or a world");
                doc();
                others.clear();
                inside(called.equals("events") ? api.events : api.functions);
            }
            return api;
        }
    }

    /** The types that plugins give the server: those of its functions' parameters and of what events answer. */
    Set<String> given() {
        Set<String> seen = new HashSet<>();
        for (String name : List.of("content", "plugin-info")) reach(new Type("named", name, List.of()), seen);
        functions.forEach(f -> f.params().forEach(p -> reach(p.type(), seen)));
        events.forEach(e -> reach(e.result(), seen));
        return seen;
    }

    private void reach(Type t, Set<String> seen) {
        if (t == null) return;
        t.of().forEach(of -> reach(of, seen));
        if (t.is("named") && seen.add(t.name())) named(t).members().forEach(m -> reach(m.type(), seen));
    }
}
