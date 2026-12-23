package io.github.siderealemu.flint.companion;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * A player begins one of the animations ({@code flint:animate}), by its place among those of
 * {@link MovesPayload}, or is done with it (-1).
 */
public record MovePayload(int entity, int move) implements CustomPacketPayload {
    public static final Type<MovePayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "animate"));
    public static final StreamCodec<FriendlyByteBuf, MovePayload> CODEC = CustomPacketPayload.codec((play, buf) -> {
        buf.writeVarInt(play.entity);
        buf.writeVarInt(play.move);
    }, buf -> new MovePayload(buf.readVarInt(), buf.readVarInt()));

    @Override
    public Type<MovePayload> type() {
        return TYPE;
    }
}
