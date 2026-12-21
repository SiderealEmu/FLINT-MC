package io.github.siderealemu.flint.companion;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * The mod's answer to the table ({@code flint:hello}): the table version it read. From then
 * on the server lets the game dig plugin blocks by itself.
 */
public record HelloPayload(int version) implements CustomPacketPayload {
    public static final Type<HelloPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "hello"));
    public static final StreamCodec<FriendlyByteBuf, HelloPayload> CODEC = CustomPacketPayload.codec(HelloPayload::write, HelloPayload::read);

    private static HelloPayload read(FriendlyByteBuf buf) {
        return new HelloPayload(buf.readVarInt());
    }

    private void write(FriendlyByteBuf buf) {
        buf.writeVarInt(version);
    }

    @Override
    public Type<HelloPayload> type() {
        return TYPE;
    }
}
