package io.github.siderealemu.flint.companion;

import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * How the server's plugins want the world to look ({@code flint:look}): the version, the number
 * of settings, and the name and value of each. One of a version this mod does not know is
 * skipped unread.
 */
public record LookPayload(int version, Map<String, String> settings) implements CustomPacketPayload {
    public static final Type<LookPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "look"));
    public static final StreamCodec<FriendlyByteBuf, LookPayload> CODEC = CustomPacketPayload.codec(LookPayload::write, LookPayload::read);
    public static final int VERSION = 1;

    private static final int MAX_SETTINGS = 1024;

    private static LookPayload read(FriendlyByteBuf buf) {
        int version = buf.readVarInt();
        Map<String, String> settings = new LinkedHashMap<>();
        if (version == VERSION) {
            int count = buf.readVarInt();
            if (count < 0 || count > MAX_SETTINGS) {
                throw new IllegalArgumentException("Flint look with " + count + " settings");
            }
            for (int i = 0; i < count; i++) {
                settings.put(buf.readUtf(64), buf.readUtf(256));
            }
        }
        buf.skipBytes(buf.readableBytes());
        return new LookPayload(version, settings);
    }

    private void write(FriendlyByteBuf buf) {
        buf.writeVarInt(version);
        buf.writeVarInt(settings.size());
        settings.forEach((name, value) -> {
            buf.writeUtf(name);
            buf.writeUtf(value);
        });
    }

    @Override
    public Type<LookPayload> type() {
        return TYPE;
    }
}
