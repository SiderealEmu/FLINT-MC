package io.github.siderealemu.flint.companion;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * Whether players see their own body when they look down ({@code flint:own_body}): the version, and
 * yes or no. It comes while the player joins, and in play whenever it changes for them.
 */
public record OwnBodyPayload(int version, boolean shown) implements CustomPacketPayload {
    public static final Type<OwnBodyPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "own_body"));
    public static final StreamCodec<FriendlyByteBuf, OwnBodyPayload> CODEC = CustomPacketPayload.codec(OwnBodyPayload::write, OwnBodyPayload::read);
    public static final int VERSION = 1;

    private static OwnBodyPayload read(FriendlyByteBuf buf) {
        int version = buf.readVarInt();
        boolean shown = version == VERSION && buf.readBoolean();
        buf.skipBytes(buf.readableBytes());
        return new OwnBodyPayload(version, shown);
    }

    private void write(FriendlyByteBuf buf) {
        buf.writeVarInt(version);
        buf.writeBoolean(shown);
    }

    @Override
    public Type<OwnBodyPayload> type() {
        return TYPE;
    }
}
