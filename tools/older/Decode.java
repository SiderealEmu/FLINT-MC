import io.netty.buffer.*;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.client.multiplayer.RegistryDataCollector;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.*;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.ClientboundUpdateTagsPacket;
import net.minecraft.network.protocol.configuration.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;

@SuppressWarnings({"unchecked", "rawtypes"})
/** Reads what the test turn_recordings (src/java/older/tests.rs) wrote for one older version with
 *  that version's own client code: registries as the client puts them together from what it is
 *  sent, then every packet. Class path: the client's jar and its libraries.
 *  Decode <file> [word: print the packets whose name has it] */
public class Decode {
    @SuppressWarnings("unchecked")
    static Object decode(Object protocol, ByteBuf b) {
        return ((StreamCodec<ByteBuf, Object>) (StreamCodec<?, ?>) ((ProtocolInfo<?>) protocol).codec()).decode(b);
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var in = new DataInputStream(new BufferedInputStream(Files.newInputStream(Path.of(a[0]))));
        var collector = new RegistryDataCollector();
        RegistryAccess.Frozen registries = null;
        Object play = null;
        Map<String, int[]> count = new TreeMap<>();
        Map<String, String> first = new TreeMap<>();
        int at = 0, ok = 0, bad = 0;
        Object vanilla = ServerPacksSource.createVanillaPackSource();
        List packs = List.of(vanilla instanceof net.minecraft.server.packs.PackResources ? vanilla : get(vanilla, "fullResources"));
        while (in.available() > 0) {
            int phase = in.read();
            byte[] body = in.readNBytes(in.readInt());
            at++;
            ByteBuf b = Unpooled.wrappedBuffer(body);
            if (phase == 2 && play == null) {
                var rm = new MultiPackResourceManager(PackType.SERVER_DATA, packs);
                registries = collector.collectGameRegistries(rm, net.minecraft.client.multiplayer.ClientRegistryLayer.createRegistryAccess().compositeAccess(), false);
                Object template;
                try { template = GameProtocols.class.getField("CLIENTBOUND_TEMPLATE").get(null); } catch (NoSuchFieldException e) { template = GameProtocols.class.getField("CLIENTBOUND").get(null); }
                play = Arrays.stream(template.getClass().getMethods()).filter(m -> m.getName().equals("bind")).findFirst().get();
                ((java.lang.reflect.Method) play).setAccessible(true);
                play = ((java.lang.reflect.Method) play).invoke(template, RegistryFriendlyByteBuf.decorator(registries));
                System.out.println("registries: " + registries.registries().count());
            }
            int id = VarInt.read(b.duplicate());
            try {
                Object p = decode(phase == 0 ? LoginProtocols.CLIENTBOUND : phase == 1 ? ConfigurationProtocols.CLIENTBOUND : play, b);
                if (b.isReadable()) throw new IllegalStateException(b.readableBytes() + " bytes left after " + p.getClass().getSimpleName());
                if (p instanceof ClientboundRegistryDataPacket r) collector.appendContents(r.registry(), r.entries());
                else if (p instanceof ClientboundUpdateTagsPacket t && phase == 1) collector.appendTags((Map) get(t, "getTags", "tags"));
                else if (p instanceof ClientboundLevelChunkWithLightPacket c) chunk(c, registries);
                ok++;
                if (a.length > 1 && (a[1].equals("values") || p.getClass().getSimpleName().toLowerCase().contains(a[1].toLowerCase()))) System.out.println(at + " " + (a[1].equals("values") ? Values.of(p) : show(p)));
            } catch (Throwable t) {
                bad++;
                Throwable c = t;
                while (c.getCause() != null && c.getCause() != c) c = c.getCause();
                String why = phase + " " + id + " " + String.valueOf(t.getMessage()).split("\n")[0].replaceAll("[0-9]{3,}", "#") + " <- " + String.valueOf(c).split("\n")[0].replaceAll("[0-9]{3,}", "#");
                count.computeIfAbsent(why, k -> new int[1])[0]++;
                first.putIfAbsent(why, at + " " + HexFormat.of().formatHex(body, 0, Math.min(body.length, 160)) + "\n      at " + Arrays.stream(c.getStackTrace()).limit(6).map(s -> s.getClassName().replaceAll(".*\\.", "") + "." + s.getMethodName() + ":" + s.getLineNumber()).toList());
            }
        }
        for (var e : count.entrySet()) System.out.println("FAIL x" + e.getValue()[0] + " " + e.getKey() + "\n   first " + first.get(e.getKey()));
        System.out.println(a[0] + " ok=" + ok + " bad=" + bad);
        System.exit(0);
    }

    /** What one of these methods gives: some have other names in other versions. */
    static Object get(Object o, String... names) throws Exception {
        for (var n : names) {
            try { return o.getClass().getMethod(n).invoke(o); } catch (NoSuchMethodException e) { /* the next */ }
        }
        throw new NoSuchMethodException(names[0]);
    }

    static Object get1(Object o, Class<?> of, Object with, String... names) throws Exception {
        for (var n : names) {
            try { return RegistryAccess.class.getMethod(n, of).invoke(o, with); } catch (NoSuchMethodException e) { /* the next */ }
        }
        throw new NoSuchMethodException(names[0]);
    }

    /** The blocks and biomes of a chunk are read later, by the level. */
    static void chunk(ClientboundLevelChunkWithLightPacket c, RegistryAccess.Frozen registries) throws Exception {
        var data = (ClientboundLevelChunkPacketData) get(c, "getChunkData", "chunkData");
        var d = data.getReadBuffer();
        Object from;
        Class<?> kind;
        try {
            kind = Class.forName("net.minecraft.world.level.chunk.PalettedContainerFactory");
            from = kind.getMethod("create", RegistryAccess.class).invoke(null, registries);
        } catch (ClassNotFoundException e) { // until 1.21.8
            kind = net.minecraft.core.Registry.class;
            var biomes = net.minecraft.core.registries.Registries.BIOME;
            from = get1(registries, net.minecraft.resources.ResourceKey.class, biomes, "registryOrThrow", "lookupOrThrow");
        }
        var section = net.minecraft.world.level.chunk.LevelChunkSection.class.getConstructor(kind);
        while (d.isReadable()) section.newInstance(from).read(d);
    }

    static String show(Object p) {
        if (p.getClass().isRecord()) return p.toString();
        var s = new StringBuilder(p.getClass().getSimpleName()).append('[');
        for (var f : p.getClass().getDeclaredFields()) {
            if (java.lang.reflect.Modifier.isStatic(f.getModifiers())) continue;
            try { f.setAccessible(true); s.append(f.getName()).append('=').append(f.get(p)).append(' '); } catch (Exception e) { s.append("? "); }
        }
        return s.append(']').toString();
    }
}
