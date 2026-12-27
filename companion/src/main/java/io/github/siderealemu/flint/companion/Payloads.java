package io.github.siderealemu.flint.companion;

import net.minecraft.network.Connection;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/** What the server and the mod say to each other. */
public final class Payloads {
    private Payloads() {
    }

    /** The codec of one of them, or null for any other. */
    public static StreamCodec<?, ?> codec(Identifier id) {
        if (id.equals(BlocksPayload.TYPE.id())) {
            return BlocksPayload.CODEC;
        }
        if (id.equals(ShapesPayload.TYPE.id())) {
            return ShapesPayload.CODEC;
        }
        if (id.equals(HelloPayload.TYPE.id())) {
            return HelloPayload.CODEC;
        }
        if (id.equals(LookPayload.TYPE.id())) {
            return LookPayload.CODEC;
        }
        if (id.equals(MovesPayload.TYPE.id())) {
            return MovesPayload.CODEC;
        }
        if (id.equals(MovesAnswerPayload.TYPE.id())) {
            return MovesAnswerPayload.CODEC;
        }
        if (id.equals(OwnBodyPayload.TYPE.id())) {
            return OwnBodyPayload.CODEC;
        }
        if (id.equals(WalkOnPayload.TYPE.id())) {
            return WalkOnPayload.CODEC;
        }
        if (id.equals(MovePayload.TYPE.id())) {
            return MovePayload.CODEC;
        }
        return null;
    }

    /** Whether a payload is one of them. */
    public static boolean isOurs(CustomPacketPayload payload) {
        return payload instanceof BlocksPayload || payload instanceof ShapesPayload || payload instanceof LookPayload || payload instanceof MovesPayload
            || payload instanceof OwnBodyPayload || payload instanceof WalkOnPayload || payload instanceof MovePayload;
    }

    /** Take one from the server, and answer it if it wants an answer. */
    public static void take(CustomPacketPayload payload, Connection connection) {
        switch (payload) {
            case BlocksPayload table -> {
                if (Companion.take(table)) {
                    answer(connection, new HelloPayload(table.version()));
                }
            }
            case ShapesPayload shapes -> Companion.take(shapes);
            case LookPayload look -> Looks.take(look);
            case MovesPayload moves -> {
                if (Moves.take(moves)) {
                    answer(connection, new MovesAnswerPayload(moves.version()));
                }
            }
            case OwnBodyPayload body -> OwnBody.take(body);
            case WalkOnPayload walk -> WalkOn.take();
            case MovePayload play -> Moves.play(play);
            default -> {
            }
        }
    }

    /**
     * (Straight to the connection: the packet listener's own way refuses, on NeoForge, what the
     * server has not told NeoForge that it takes.)
     */
    private static void answer(Connection connection, CustomPacketPayload payload) {
        connection.send(new ServerboundCustomPayloadPacket(payload));
    }
}
