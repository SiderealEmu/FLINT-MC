import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.server.Bootstrap;

/** Decodes every captured clientbound packet with vanilla's own codecs. */
public class Validate {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        RegistryAccess.Frozen ra = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        ProtocolInfo<?> play = GameProtocols.CLIENTBOUND_TEMPLATE.bind(RegistryFriendlyByteBuf.decorator(ra));
        int ok = 0, bad = 0, skipped = 0;
        List<Path> files = new ArrayList<>();
        try (var s = Files.list(Path.of(args[0]))) { s.sorted().forEach(files::add); }
        for (Path f : files) {
            String n = f.getFileName().toString();
            String[] p = n.replace(".bin", "").split("_");
            String phase = p[1];
            int id = Integer.parseInt(p[2], 16);
            ProtocolInfo<?> proto = switch (phase) {
                case "login" -> LoginProtocols.CLIENTBOUND;
                case "config" -> ConfigurationProtocols.CLIENTBOUND;
                case "play" -> play;
                default -> null;
            };
            if (proto == null) { skipped++; continue; }
            byte[] body = Files.readAllBytes(f);
            ByteBuf buf = Unpooled.buffer();
            new FriendlyByteBuf(buf).writeVarInt(id);
            buf.writeBytes(body);
            try {
                Object pk = ((io.netty.handler.codec.DecoderException) null == null ? ((net.minecraft.network.codec.StreamCodec<ByteBuf, Object>) (net.minecraft.network.codec.StreamCodec) proto.codec()).decode(buf) : null);
                if (buf.readableBytes() != 0) {
                    bad++;
                    System.out.println("TRAILING " + n + " " + buf.readableBytes() + " bytes after " + pk.getClass().getSimpleName());
                } else {
                    ok++;
                    if (args.length > 1) System.out.println("ok " + n + " " + pk);
                }
            } catch (Throwable t) {
                String msg = String.valueOf(t);
                if (msg.contains("dimension_type") || msg.contains("Unknown registry") || msg.contains("worldgen")) { skipped++; System.out.println("SKIP(needs world registries) " + n); continue; }
                bad++;
                System.out.println("FAIL " + n + ": " + t);
            }
        }
        System.out.println("ok=" + ok + " bad=" + bad + " skipped=" + skipped);
    }
}
