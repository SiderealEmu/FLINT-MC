// Builds the Flint companion mod into build/flint-companion-<version>.jar.
//
//     cd companion
//     java Build.java
//
// The jar is one for Fabric and NeoForge: both run the game with the names it comes with and have
// Mixin and MixinExtras, and the mod uses nothing else of theirs.
//
// Needs a JDK 25 (Minecraft 26.4's own class files need its compiler) and nothing else: no
// Gradle and no remapping, because Minecraft 26.x ships with Mojang's own names and Fabric
// runs it that way, so the mod is compiled straight against the game's client jar. It works
// the same on Windows, macOS and Linux.
//
// Downloads, kept in build/cache and checked against their SHA-1:
//  - the 26.4.1 client jar, and the server jar for the libraries the game is built on, from
//    Mojang (the hashes come from Mojang's version manifest);
//  - Mixin and MixinExtras from Maven Central (pinned hashes below). Fabric Loader brings
//    both at run time, so the jar holds only the mod's own classes.
//
// Before writing the jar it checks that every method the mod hooks into exists in the client
// with the same signature, and still makes the call that a hook goes in at, so a Minecraft update that moves one fails here, not in the game.
// `java Build.java neoforge` checks the game as NeoForge changes it as well: it has NeoForge's
// installer make that one (in build/neoforge, with what it downloads from NeoForge's Maven).
// `java Build.java shaders` compiles every shader of the server's look with glslangValidator (the
// package glslang-tools), with and without Distant Horizons: one that fails turns off the whole look.

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.lang.reflect.Method;
import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.FileTime;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.jar.Attributes;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.spi.ToolProvider;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

public class Build {
    static final String MINECRAFT = "26.4.1";
    static final String MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
    static final String CENTRAL = "https://repo1.maven.org/maven2/";
    /** Compile-time only: name, Maven path, SHA-1. */
    static final String[][] MAVEN = {
        {"sponge-mixin.jar", "net/fabricmc/sponge-mixin/0.17.5%2Bmixin.0.8.7/sponge-mixin-0.17.5%2Bmixin.0.8.7.jar", "0cef8519a91129d0c21fa03bb9378f0e8ca810e5"},
        {"mixinextras.jar", "io/github/llamalad7/mixinextras-common/0.5.0/mixinextras-common-0.5.0.jar", "286da96036621082491d971dfc62bee8fc37d161"},
    };
    static final String NEOFORGE = "26.4.1.7-beta";
    static final String NEOFORGE_MAVEN = "https://maven.neoforged.net/releases/net/neoforged/";
    static final String NEOFORGE_SHA1 = "228594e2f58f530571743ae8e07c8d8fbd3c2cd8";
    /** Jar entries get this time, so the same sources make the same jar. */
    static final FileTime EPOCH = FileTime.fromMillis(315532800000L);

    static final HttpClient HTTP = HttpClient.newBuilder().followRedirects(HttpClient.Redirect.NORMAL).build();
    static final Path BUILD = Path.of("build");
    static final Path CACHE = BUILD.resolve("cache");

    public static void main(String[] args) throws Exception {
        if (!Files.exists(Path.of("src/main/resources/fabric.mod.json"))) {
            fail("Run this from the companion folder: cd companion && java Build.java");
        }
        if (Runtime.version().feature() < 25) {
            fail("This needs a JDK 25 or newer (this is Java " + Runtime.version().feature() + ")");
        }
        Files.createDirectories(CACHE);
        String version = field(Files.readString(Path.of("src/main/resources/fabric.mod.json")), "version");

        // The game: client jar, and the server jar for its libraries.
        Path client = CACHE.resolve("client-" + MINECRAFT + ".jar");
        Path server = CACHE.resolve("server-" + MINECRAFT + ".jar");
        if (!Files.exists(client) || !Files.exists(server)) {
            String manifest = text(MANIFEST);
            Matcher m = Pattern.compile("\\{[^{}]*\"id\":\\s*\"" + Pattern.quote(MINECRAFT) + "\"[^{}]*\\}").matcher(manifest);
            if (!m.find()) {
                fail("Minecraft " + MINECRAFT + " is not in Mojang's version manifest");
            }
            String entry = m.group();
            String json = new String(fetch(field(entry, "url"), field(entry, "sha1")), StandardCharsets.UTF_8);
            for (String side : new String[] {"client", "server"}) {
                Matcher d = Pattern.compile("\"" + side + "\":\\s*(\\{[^{}]*\\})").matcher(json);
                if (!d.find()) {
                    fail("No " + side + " download for Minecraft " + MINECRAFT);
                }
                Path to = side.equals("client") ? client : server;
                Files.write(to, fetch(field(d.group(1), "url"), field(d.group(1), "sha1")));
            }
        }
        Path libraries = CACHE.resolve("libraries-" + MINECRAFT);
        if (!Files.exists(libraries)) {
            unpackLibraries(server, libraries);
        }
        List<Path> classpath = new ArrayList<>();
        classpath.add(client);
        for (String[] dep : MAVEN) {
            Path to = CACHE.resolve(dep[0]);
            if (!Files.exists(to) || !sha1(Files.readAllBytes(to)).equals(dep[2])) {
                Files.write(to, fetch(CENTRAL + dep[1], dep[2]));
            }
            classpath.add(to);
        }
        try (Stream<Path> s = Files.walk(libraries)) {
            s.filter(p -> p.toString().endsWith(".jar")).sorted().forEach(classpath::add);
        }

        // Compile.
        Path classes = BUILD.resolve("classes");
        deleteTree(classes);
        Files.createDirectories(classes);
        List<String> sources;
        try (Stream<Path> s = Files.walk(Path.of("src/main/java"))) {
            sources = s.filter(p -> p.toString().endsWith(".java")).map(Path::toString).sorted().toList();
        }
        List<String> javacArgs = new ArrayList<>(List.of("--release", "21", "-proc:none", "-encoding", "UTF-8", "-Xlint:all,-options,-classfile", "-Werror",
            "-cp", String.join(java.io.File.pathSeparator, classpath.stream().map(Path::toString).toList()), "-d", classes.toString()));
        javacArgs.addAll(sources);
        if (run("javac", javacArgs) != 0) {
            fail("The mod does not compile against Minecraft " + MINECRAFT);
        }

        // Every hook must find its method in the client.
        checkTargets(classes, client, "Minecraft " + MINECRAFT);
        if (List.of(args).contains("neoforge")) {
            checkTargets(classes, neoforge(client), "NeoForge " + NEOFORGE);
        }
        if (List.of(args).contains("shaders")) {
            checkShaders(classes);
        }

        // The jar: classes, resources and the licences.
        Path jar = BUILD.resolve("flint-companion-" + version + ".jar");
        Map<String, byte[]> files = new LinkedHashMap<>();
        addTree(files, classes);
        addTree(files, Path.of("src/main/resources"));
        for (String licence : new String[] {"LICENSE-MIT", "LICENSE-APACHE"}) {
            Path p = Path.of(licence);
            if (Files.exists(p)) {
                files.put(licence, Files.readAllBytes(p));
            }
        }
        Manifest mf = new Manifest();
        mf.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
        // (META-INF/neoforge.mods.toml takes the version from here.)
        mf.getMainAttributes().put(Attributes.Name.IMPLEMENTATION_VERSION, version);
        try (OutputStream out = Files.newOutputStream(jar); JarOutputStream j = new JarOutputStream(out)) {
            JarEntry me = new JarEntry("META-INF/MANIFEST.MF");
            me.setLastModifiedTime(EPOCH);
            j.putNextEntry(me);
            mf.write(j);
            j.closeEntry();
            for (Map.Entry<String, byte[]> f : files.entrySet()) {
                JarEntry e = new JarEntry(f.getKey());
                e.setLastModifiedTime(EPOCH);
                j.putNextEntry(e);
                j.write(f.getValue());
                j.closeEntry();
            }
        }
        System.out.println("Built " + jar + " (" + Files.size(jar) + " bytes, sha1 " + sha1(Files.readAllBytes(jar)) + ") for Minecraft " + MINECRAFT);
    }

    /** The game's client as NeoForge's installer makes it for a launcher. */
    static Path neoforge(Path client) throws Exception {
        Path home = BUILD.resolve("neoforge");
        Path patched = home.resolve("libraries/net/neoforged/minecraft-client-patched/" + NEOFORGE + "/minecraft-client-patched-" + NEOFORGE + ".jar");
        if (Files.exists(patched)) {
            return patched;
        }
        Path installer = CACHE.resolve("neoforge-" + NEOFORGE + "-installer.jar");
        Files.write(installer, fetch(NEOFORGE_MAVEN + "neoforge/" + NEOFORGE + "/neoforge-" + NEOFORGE + "-installer.jar", NEOFORGE_SHA1));
        // It wants a launcher's folder that has run this version of the game.
        Path version = home.resolve("versions").resolve(MINECRAFT);
        Files.createDirectories(version);
        Files.copy(client, version.resolve(MINECRAFT + ".jar"), StandardCopyOption.REPLACE_EXISTING);
        Files.writeString(home.resolve("launcher_profiles.json"), "{\"profiles\":{}}");
        Path java = Path.of(System.getProperty("java.home"), "bin", "java");
        Process p = new ProcessBuilder(java.toString(), "-jar", installer.toAbsolutePath().toString(), "--install-client", home.toAbsolutePath().toString())
            .directory(BUILD.toFile()).redirectErrorStream(true).redirectOutput(BUILD.resolve("neoforge.log").toFile()).start();
        if (p.waitFor() != 0 || !Files.exists(patched)) {
            fail("NeoForge's installer failed: see build/neoforge.log");
        }
        return patched;
    }

    /**
     * Read each mixin's target class and each hook's method from the compiled annotations
     * (javap prints them), and look the method up in the client jar.
     */
    static void checkTargets(Path classes, Path client, String game) throws IOException {
        List<Path> mixins;
        try (Stream<Path> s = Files.walk(classes)) {
            mixins = s.filter(p -> p.toString().endsWith("Mixin.class")).sorted().toList();
        }
        Pattern target = Pattern.compile("org\\.spongepowered\\.asm\\.mixin\\.Mixin\\(\\s*(?:value=\\[class L([\\w/$]+);\\]|targets=\\[\"([\\w.$]+)\"\\])");
        // (Several, when one hook goes into more than one method.)
        Pattern hook = Pattern.compile("method=\\[\"([^\\]]+)\"\\]");
        // A hook that goes in at a call says which one, before its annotation ends.
        Pattern call = Pattern.compile("^\\s*target=\"L([^;\"]+);([^\"]+)\"", Pattern.MULTILINE);
        int checked = 0;
        List<String> missing = new ArrayList<>();
        for (Path mixin : mixins) {
            String dump = javap("-v", "-p", mixin.toString());
            Matcher t = target.matcher(dump);
            if (!t.find()) {
                fail("No @Mixin target found in " + mixin);
            }
            String owner = t.group(1) != null ? t.group(1).replace('/', '.') : t.group(2);
            Map<String, String> methods = members(owner, client, game);
            Matcher h = hook.matcher(dump);
            while (h.find()) {
                StringBuilder code = new StringBuilder();
                for (String method : h.group(1).split("\",\"")) {
                    checked++;
                    // (With a star at its end it is any of that name.)
                    List<String> found = methods.keySet().stream().filter(m -> method.endsWith("*") ? m.startsWith(method.replace('*', '(')) : m.equals(method)).toList();
                    if (found.isEmpty()) {
                        missing.add(owner + "." + method + " (" + mixin.getFileName() + ")");
                    }
                    found.forEach(m -> code.append(methods.get(m)));
                }
                int end = dump.indexOf("\n        )", h.end());
                Matcher c = call.matcher(dump.substring(h.end(), end < 0 ? dump.length() : end));
                while (c.find()) {
                    String called = c.group(2).replaceFirst("[(]", ":(");
                    // (javap leaves the class out where a class calls a method of its own.)
                    if (!code.toString().contains("Method " + c.group(1) + "." + called + "\n")
                        && !(c.group(1).equals(owner.replace('.', '/')) && code.toString().contains("Method " + called + "\n"))) {
                        missing.add(owner + "." + h.group(1) + " that calls " + c.group(1) + "." + c.group(2) + " (" + mixin.getFileName() + ")");
                    }
                }
            }
        }
        if (checked == 0) {
            fail("No hooks found to check");
        }
        if (!missing.isEmpty()) {
            fail(game + " has no such method:\n  " + String.join("\n  ", missing));
        }
        System.out.println("All " + checked + " hooks find their methods in " + game);
    }

    /** A class's methods as name plus descriptor, constructors as {@code <init>}, each with its code. */
    static Map<String, String> members(String owner, Path client, String game) {
        String dump = javap("-p", "-s", "-c", "-cp", client.toString(), owner);
        Map<String, String> out = new TreeMap<>();
        String name = null;
        String in = null;
        for (String line : dump.split("\\R")) {
            String l = line.trim();
            int paren = l.indexOf('(');
            if (in != null && l.contains("// ")) {
                out.merge(in, l + "\n", String::concat);
            } else if (l.startsWith("descriptor:")) {
                if (name != null) {
                    in = name + l.substring("descriptor:".length()).trim();
                    out.put(in, "");
                }
                name = null;
            } else if (paren > 0 && l.endsWith(";")) {
                String head = l.substring(0, paren);
                String n = head.substring(head.lastIndexOf(' ') + 1);
                name = n.equals(owner) ? "<init>" : n;
            } else {
                name = null;
            }
        }
        if (out.isEmpty()) {
            fail(game + " has no class " + owner);
        }
        return out;
    }

    /** What Iris puts before the programs that draw Distant Horizons' land, as far as the look uses it. */
    static final String FAR_LAND = "#define DH_BLOCK_UNKNOWN 0\n#define DH_BLOCK_LEAVES 1\n#define DH_BLOCK_LAVA 6\n#define DH_BLOCK_WATER 12\n"
        + "#define DH_BLOCK_ILLUMINATED 15\nuniform int dhMaterialId;\n";

    /**
     * Compile every program of the look as the mod writes it: for the three worlds, with the lowest and the
     * highest quality, with and without Distant Horizons. Iris turns off all of it when one program fails,
     * and those for far land are only compiled in games that have that mod.
     */
    static void checkShaders(Path classes) throws Exception {
        Map<String, byte[]> files;
        URL[] from = {classes.toUri().toURL(), Path.of("src/main/resources").toUri().toURL()};
        try (URLClassLoader mod = new URLClassLoader(from)) {
            Method all = mod.loadClass("io.github.siderealemu.flint.companion.LookPack").getDeclaredMethod("files", Map.class);
            all.setAccessible(true);
            @SuppressWarnings("unchecked")
            Map<String, byte[]> made = (Map<String, byte[]>) all.invoke(null, Map.of());
            files = made;
        }
        Path folder = BUILD.resolve("shaders");
        deleteTree(folder);
        List<String> command = new ArrayList<>(List.of("glslangValidator"));
        String profiles = new String(files.get("shaders.properties"), StandardCharsets.UTF_8);
        for (String quality : new String[] {"LOW", "ULTRA"}) {
            Matcher profile = Pattern.compile("(?m)^profile\\." + quality + "=(.*)$").matcher(profiles);
            if (!profile.find()) {
                fail("shaders.properties has no profile " + quality);
            }
            for (boolean farLand : new boolean[] {false, true}) {
                for (String name : files.keySet()) {
                    boolean vertex = name.endsWith(".vsh");
                    boolean drawsFarLand = name.contains("dh_");
                    if (!vertex && !name.endsWith(".fsh") || drawsFarLand && !farLand) {
                        continue;
                    }
                    String source = included(files, name);
                    for (String option : profile.group(1).trim().split(" +")) {
                        String[] o = option.split("=");
                        source = source.replaceAll("(?m)^(#define " + o[0] + "|const \\w+ " + o[0] + " =) [0-9.]+", "$1 " + o[1]);
                    }
                    int first = source.indexOf('\n') + 1; // (after #version)
                    source = source.substring(0, first) + (farLand ? "#define DISTANT_HORIZONS\n" : "") + (drawsFarLand ? FAR_LAND : "") + source.substring(first);
                    Path to = folder.resolve(quality + (farLand ? "-far-land/" : "/") + name.replace(".vsh", ".vert").replace(".fsh", ".frag"));
                    Files.createDirectories(to.getParent());
                    Files.writeString(to, source);
                    command.add(to.toString());
                }
            }
        }
        String said;
        int end;
        try {
            Process p = new ProcessBuilder(command).redirectErrorStream(true).start();
            said = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            end = p.waitFor();
        } catch (IOException e) {
            fail("glslangValidator does not start (it is in the package glslang-tools): " + e.getMessage());
            return;
        }
        if (end != 0) {
            said.lines().filter(l -> l.startsWith("ERROR")).limit(20).forEach(System.err::println);
            fail("The look's shaders do not compile (they are in " + folder + " as they were tried)");
        }
        System.out.println("All " + (command.size() - 1) + " shaders of the look compile");
    }

    /** A program with the files it includes put in. */
    static String included(Map<String, byte[]> files, String name) {
        byte[] file = files.get(name);
        if (file == null) {
            fail("The look includes " + name + ", which it does not have");
        }
        Matcher m = Pattern.compile("(?m)^#include \"/([^\"]+)\"$").matcher(new String(file, StandardCharsets.UTF_8));
        return m.replaceAll(i -> Matcher.quoteReplacement(included(files, i.group(1))));
    }

    static String javap(String... args) {
        ToolProvider javap = ToolProvider.findFirst("javap").orElseThrow(() -> new IllegalStateException("This JDK has no javap"));
        StringWriter out = new StringWriter();
        StringWriter err = new StringWriter();
        javap.run(new PrintWriter(out), new PrintWriter(err), args);
        return out.toString();
    }

    static int run(String tool, List<String> args) {
        ToolProvider t = ToolProvider.findFirst(tool).orElseThrow(() -> new IllegalStateException("This JDK has no " + tool));
        return t.run(System.out, System.err, args.toArray(String[]::new));
    }

    /** The server jar bundles the libraries the game is built on under META-INF/libraries. */
    static void unpackLibraries(Path server, Path to) throws IOException {
        Path part = to.resolveSibling(to.getFileName() + ".part");
        deleteTree(part);
        try (ZipFile zip = new ZipFile(server.toFile())) {
            for (ZipEntry e : zip.stream().toList()) {
                String n = e.getName();
                if (!e.isDirectory() && n.startsWith("META-INF/libraries/") && n.endsWith(".jar") && !n.contains("..")) {
                    Path out = part.resolve(n.substring("META-INF/libraries/".length()));
                    Files.createDirectories(out.getParent());
                    try (InputStream in = zip.getInputStream(e)) {
                        Files.copy(in, out);
                    }
                }
            }
        }
        Files.move(part, to);
    }

    static void addTree(Map<String, byte[]> files, Path root) throws IOException {
        List<Path> all;
        try (Stream<Path> s = Files.walk(root)) {
            all = s.filter(Files::isRegularFile).sorted().toList();
        }
        for (Path p : all) {
            files.put(root.relativize(p).toString().replace('\\', '/'), Files.readAllBytes(p));
        }
    }

    static void deleteTree(Path root) throws IOException {
        if (!Files.exists(root)) {
            return;
        }
        try (Stream<Path> s = Files.walk(root)) {
            for (Path p : s.sorted((a, b) -> b.getNameCount() - a.getNameCount()).toList()) {
                Files.delete(p);
            }
        }
    }

    /** A string field of a flat JSON object. */
    static String field(String json, String key) {
        Matcher m = Pattern.compile("\"" + Pattern.quote(key) + "\":\\s*\"([^\"]*)\"").matcher(json);
        if (!m.find()) {
            fail("No \"" + key + "\" in " + json.substring(0, Math.min(200, json.length())));
        }
        return m.group(1);
    }

    static String text(String url) throws Exception {
        return new String(fetch(url, null), StandardCharsets.UTF_8);
    }

    /** Download a file (Maven Central answers 429 when busy: wait and try again). */
    static byte[] fetch(String url, String sha1) throws Exception {
        System.out.println("Downloading " + url);
        for (int attempt = 1; ; attempt++) {
            HttpResponse<byte[]> r = HTTP.send(HttpRequest.newBuilder(URI.create(url)).header("User-Agent", "flint-companion-build").build(), HttpResponse.BodyHandlers.ofByteArray());
            if (r.statusCode() == 200) {
                byte[] body = r.body();
                if (sha1 != null && !sha1(body).equals(sha1)) {
                    fail(url + " does not have the SHA-1 it should (" + sha1(body) + ", not " + sha1 + ")");
                }
                return body;
            }
            if ((r.statusCode() == 429 || r.statusCode() >= 500) && attempt < 6) {
                Thread.sleep(2000L * attempt * attempt);
                continue;
            }
            fail(url + " answered " + r.statusCode());
        }
    }

    static String sha1(byte[] data) throws Exception {
        return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-1").digest(data));
    }

    static void fail(String why) {
        System.err.println("Build failed: " + why);
        System.exit(1);
    }
}
