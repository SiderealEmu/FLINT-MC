import io.netty.buffer.*;
import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.*;
import net.minecraft.network.protocol.*;
import net.minecraft.network.protocol.game.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.*;

/** Decode.java for the versions before 1.20.5, whose registries come in one tag and whose items
 *  have one: every tag of an item is looked at as its tooltip does.
 *  DecodeOld <file> [word: print the packets whose name has it] */
@SuppressWarnings({"unchecked", "rawtypes"})
public class DecodeOld {
    static int stacks = 0;
    static boolean show;
    static Map<String, int[]> count = new TreeMap<>();
    static Map<String, String> first = new TreeMap<>();

    static Packet<?> decode(int phase, FriendlyByteBuf b) throws Exception {
        var protocol = phase == 0 ? ConnectionProtocol.LOGIN : phase == 2 ? ConnectionProtocol.PLAY : ConnectionProtocol.valueOf("CONFIGURATION");
        int id = b.readVarInt();
        Object of = protocol;
        for (var m : ConnectionProtocol.class.getMethods()) if (m.getName().equals("codec")) of = m.invoke(protocol, PacketFlow.CLIENTBOUND);
        for (var m : of.getClass().getMethods()) {
            if (!m.getName().equals("createPacket")) continue;
            m.setAccessible(true);
            try {
                return (Packet<?>) (m.getParameterCount() == 3 ? m.invoke(of, PacketFlow.CLIENTBOUND, id, b) : m.invoke(of, id, b));
            } catch (InvocationTargetException e) {
                throw e.getCause() instanceof Exception c ? c : e;
            }
        }
        throw new IllegalStateException("createPacket");
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        show = a.length > 2;
        var in = new DataInputStream(new BufferedInputStream(Files.newInputStream(Path.of(a[0]))));
        RegistryAccess.Frozen registries = null;
        int at = 0, ok = 0, bad = 0;
        while (in.available() > 0) {
            int phase = in.read();
            byte[] body = in.readNBytes(in.readInt());
            at++;
            var b = new FriendlyByteBuf(Unpooled.wrappedBuffer(body));
            int id = new FriendlyByteBuf(b.duplicate()).readVarInt();
            try {
                Packet<?> p = decode(phase, b);
                if (p == null) throw new IllegalStateException("no packet " + id);
                if (b.isReadable()) throw new IllegalStateException(b.readableBytes() + " bytes left after " + p.getClass().getSimpleName());
                for (var m : p.getClass().getMethods()) {
                    if (RegistryAccess.class.isAssignableFrom(m.getReturnType()) && m.getParameterCount() == 0) {
                        registries = (RegistryAccess.Frozen) m.invoke(p);
                        System.out.println("registries: " + registries.registries().count());
                    }
                }
                if (p instanceof ClientboundLevelChunkWithLightPacket c) {
                    var d = c.getChunkData().getReadBuffer();
                    while (d.isReadable()) new net.minecraft.world.level.chunk.LevelChunkSection(registries.registryOrThrow(Registries.BIOME)).read(d);
                }
                look(p, 0);
                ok++;
                if (a.length > 1 && !show && (a[1].equals("values") || p.getClass().getSimpleName().toLowerCase().contains(a[1].toLowerCase()))) System.out.println(at + " " + (a[1].equals("values") ? Values.of(p) : text(p, 0)));
            } catch (Throwable t) {
                bad++;
                Throwable c = t;
                while (c.getCause() != null && c.getCause() != c) c = c.getCause();
                String why = phase + " " + id + " " + String.valueOf(c).split("\n")[0].replaceAll("[0-9]{3,}", "#");
                count.computeIfAbsent(why, k -> new int[1])[0]++;
                first.putIfAbsent(why, at + " " + HexFormat.of().formatHex(body, 0, Math.min(body.length, 160)) + "\n      at " + Arrays.stream(c.getStackTrace()).limit(8).map(s -> s.getClassName().replaceAll(".*\\.", "") + "." + s.getMethodName() + ":" + s.getLineNumber()).toList());
            }
        }
        for (var e : count.entrySet()) System.out.println("FAIL x" + e.getValue()[0] + " " + e.getKey() + "\n   first " + first.get(e.getKey()));
        System.out.println(a[0] + " ok=" + ok + " bad=" + bad + " stacks=" + stacks);
        System.exit(0);
    }

    /** Every stack in a packet: what its tooltip says. */
    static void look(Object o, int deep) throws Exception {
        if (o == null || deep > 4) return;
        if (o instanceof ItemStack s) {
            if (s.isEmpty()) return;
            stacks++;
            var l = s.getTooltipLines(null, TooltipFlag.Default.ADVANCED);
            s.hasFoil();
            s.getTooltipImage();
            net.minecraft.world.level.block.entity.BlockEntityType.class.getName();
            if (show) System.out.println(s + " " + s.getTag() + "\n    " + l.stream().map(c -> c.getString() + "").toList());
        } else if (o instanceof Collection<?> c) {
            for (var e : c) look(e, deep + 1);
        } else if (o instanceof Optional<?> p) {
            if (p.isPresent()) look(p.get(), deep + 1);
        } else if (o.getClass().getName().startsWith("net.minecraft.") && !o.getClass().isEnum() || o.getClass().getSimpleName().equals("Pair")) {
            if (o instanceof net.minecraft.core.Registry || o instanceof net.minecraft.core.Holder || o instanceof RegistryAccess || o instanceof Item || o instanceof net.minecraft.world.level.block.Block) return;
            for (Class<?> k = o.getClass(); k != null && k != Object.class; k = k.getSuperclass()) {
                for (var f : k.getDeclaredFields()) {
                    if (Modifier.isStatic(f.getModifiers()) || f.getType().isPrimitive()) continue;
                    f.setAccessible(true);
                    look(f.get(o), deep + 1);
                }
            }
        }
    }

    static String text(Object p, int deep) {
        if (p == null) return "null";
        if (p.getClass().isRecord() || deep > 0) return String.valueOf(p);
        var s = new StringBuilder(p.getClass().getSimpleName()).append('[');
        for (var f : p.getClass().getDeclaredFields()) {
            if (Modifier.isStatic(f.getModifiers())) continue;
            try { f.setAccessible(true); s.append(f.getName()).append('=').append(text(f.get(p), 1)).append(' '); } catch (Exception e) { s.append("? "); }
        }
        return s.append(']').toString();
    }
}
