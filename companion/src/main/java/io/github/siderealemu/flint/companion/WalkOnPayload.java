package io.github.siderealemu.flint.companion;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * The player walks on into another dimension ({@code flint:walk_on}, with nothing in it): the
 * loading screen that the next respawn packet would bring is left out. The land around the player
 * is on its way.
 */
public record WalkOnPayload() implements CustomPacketPayload {
    public static final Type<WalkOnPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "walk_on"));
    public static final StreamCodec<FriendlyByteBuf, WalkOnPayload> CODEC = CustomPacketPayload.codec((walk, buf) -> {
    }, buf -> {
        buf.skipBytes(buf.readableBytes());
        return new WalkOnPayload();
    });

    @Override
    public Type<WalkOnPayload> type() {
        return TYPE;
    }
}
