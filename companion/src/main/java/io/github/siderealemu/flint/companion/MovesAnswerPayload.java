package io.github.siderealemu.flint.companion;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * The mod's answer to the animations ({@code flint:animated}): the version it read. From then on
 * the server says which of them plays, rather than have the game make a movement of its own.
 */
public record MovesAnswerPayload(int version) implements CustomPacketPayload {
    public static final Type<MovesAnswerPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "animated"));
    public static final StreamCodec<FriendlyByteBuf, MovesAnswerPayload> CODEC =
        CustomPacketPayload.codec((answer, buf) -> buf.writeVarInt(answer.version), buf -> new MovesAnswerPayload(buf.readVarInt()));

    @Override
    public Type<MovesAnswerPayload> type() {
        return TYPE;
    }
}
