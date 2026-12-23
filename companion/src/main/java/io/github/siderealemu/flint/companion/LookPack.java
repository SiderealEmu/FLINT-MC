package io.github.siderealemu.flint.companion;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * The shader pack: the mod's own programs ({@code flint_look} in the jar) with the server's
 * settings. The server sends numbers and nothing else gets into the programs: a setting the mod
 * does not know, or whose value is not as many numbers as it should be, is left at its default.
 */
final class LookPack {
    static final String NAME = "Flint";
    private static final String HOME = "/flint_look/";
    private static final String[] FILES = {
        "shaders.properties", "block.properties", "lang/en_US.lang", "lib/common.glsl", "lib/sky.glsl", "lib/shadow.glsl", "lib/light.glsl", "lib/material.glsl",
        "lib/water.glsl", "lib/depth.glsl", "lib/clouds.glsl", "lib/cloudpicture.glsl", "program/solid.glsl", "program/clear.glsl", "program/shadow.glsl", "program/screen.vsh.glsl", "program/deferred.glsl",
        "program/composite.glsl", "program/final.glsl", "program/sky.glsl", "program/weather.glsl", "program/far.glsl",
        "program/clouds.glsl", "program/overcast.glsl",
    };
    /** The programs of the pack: which of the files above each is made of, and with what. */
    private static final String[][] PROGRAMS = {
        {"gbuffers_basic", "solid", "PLAIN"}, {"gbuffers_line", "solid", "PLAIN"}, {"gbuffers_textured", "solid"}, {"gbuffers_textured_lit", "solid"},
        {"gbuffers_particles", "solid"}, {"gbuffers_terrain", "solid", "TERRAIN"}, {"gbuffers_block", "solid"}, {"gbuffers_beaconbeam", "solid", "GLOWS"},
        {"gbuffers_entities", "solid", "CREATURE"}, {"gbuffers_entities_glowing", "solid", "CREATURE"}, {"gbuffers_spidereyes", "solid", "GLOWS"},
        {"gbuffers_lightning", "solid", "PLAIN", "GLOWS"}, {"gbuffers_hand", "solid", "HAND"}, {"gbuffers_water", "clear"}, {"gbuffers_hand_water", "clear"},
        {"gbuffers_weather", "weather"}, {"gbuffers_skybasic", "sky"}, {"gbuffers_skytextured", "sky"}, {"shadow", "shadow"},
        {"dh_terrain", "far"}, {"dh_water", "far", "CLEAR"},
    };
    /** The passes over the whole screen, in their order, and the file each is. */
    private static final String[][] SCREENS = {{"deferred", "deferred"}, {"deferred1", "clouds"}, {"deferred2", "overcast"}, {"composite", "composite"}, {"final", "final"}};
    private static final Pattern NUMBER = Pattern.compile("-?[0-9]{1,6}(\\.[0-9]{1,9})?");

    private LookPack() {
    }

    /** Write the pack into a folder. False when it is there already, just like this. */
    static boolean write(Path pack, Map<String, String> settings) throws IOException {
        Path shaders = pack.resolve("shaders");
        Map<String, byte[]> files = files(settings);
        boolean changed = false;
        for (Map.Entry<String, byte[]> e : files.entrySet()) {
            Path to = shaders.resolve(e.getKey());
            if (!Files.exists(to) || !Arrays.equals(Files.readAllBytes(to), e.getValue())) {
                Files.createDirectories(to.getParent());
                Files.write(to, e.getValue());
                changed = true;
            }
        }
        return changed;
    }

    static Map<String, byte[]> files(Map<String, String> settings) throws IOException {
        Map<String, byte[]> out = new LinkedHashMap<>();
        for (String file : FILES) {
            out.put(file, resource(file));
        }
        out.put("lib/look.glsl", utf8(look(new String(resource("look.defaults"), StandardCharsets.UTF_8), settings)));
        // The three worlds: only the overworld has a sun.
        for (String[] world : new String[][] {{"", "HAS_SUN"}, {"world-1/", "NETHER"}, {"world1/", "END"}}) {
            for (String[] p : PROGRAMS) {
                String[] with = Arrays.copyOfRange(p, 2, p.length);
                out.put(world[0] + p[0] + ".vsh", program(p[1], world[1], "VSH", with));
                out.put(world[0] + p[0] + ".fsh", program(p[1], world[1], "FSH", with));
            }
            for (String[] p : SCREENS) {
                out.put(world[0] + p[0] + ".vsh", program("screen.vsh", world[1], "VSH"));
                out.put(world[0] + p[0] + ".fsh", program(p[1], world[1], "FSH"));
            }
        }
        return out;
    }

    private static byte[] program(String file, String world, String stage, String... with) {
        StringBuilder s = new StringBuilder("#version 330 compatibility\n#define ").append(world).append("\n#define ").append(stage).append('\n');
        for (String w : with) {
            s.append("#define ").append(w).append('\n');
        }
        return utf8(s.append("#include \"/program/").append(file).append(".glsl\"\n").toString());
    }

    /** The settings as the programs read them: {@code sun.low = 1 0.5 0.2} becomes {@code LOOK_SUN_LOW}. */
    static String look(String defaults, Map<String, String> settings) {
        StringBuilder s = new StringBuilder("// How the server wants the world to look. Written by the Flint companion mod.\n");
        for (String line : defaults.split("\n")) {
            int eq = line.indexOf('=');
            if (line.startsWith("#") || eq < 0) {
                continue;
            }
            String name = line.substring(0, eq).trim();
            String[] usual = line.substring(eq + 1).trim().split(" +");
            String[] value = settings.getOrDefault(name, "").trim().split(" +");
            if (value.length != usual.length || !Arrays.stream(value).allMatch(v -> NUMBER.matcher(v).matches())) {
                value = usual;
            }
            for (int i = 0; i < value.length; i++) {
                value[i] = value[i].contains(".") ? value[i] : value[i] + ".0";
            }
            if (name.equals("sun.tilt")) {
                s.append("const float sunPathRotation = ").append(value[0]).append(";\n");
                continue;
            }
            String word = value.length == 1 ? value[0] : "vec3(" + String.join(", ", value) + ")";
            s.append("#define LOOK_").append(name.toUpperCase(Locale.ROOT).replace('.', '_')).append(' ').append(word).append('\n');
        }
        return s.append("#if defined NETHER\n#define AIR_COLOR LOOK_NETHER_AIR\n#define AIR_THICK LOOK_NETHER_MIST\n")
            .append("#else\n#define AIR_COLOR LOOK_END_AIR\n#define AIR_THICK LOOK_END_MIST\n#endif\n").toString();
    }

    private static byte[] resource(String name) throws IOException {
        try (InputStream in = LookPack.class.getResourceAsStream(HOME + name)) {
            if (in == null) {
                throw new IOException("the mod's jar has no " + name);
            }
            return in.readAllBytes();
        }
    }

    private static byte[] utf8(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }
}
