package io.github.siderealemu.flint.companion;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * The animations the server's plugins have for players' bodies ({@code flint:animations}): the
 * version, how many there are, and of each its length, its end and the moments of its bones. One
 * of a version this mod does not know is skipped unread.
 */
public record MovesPayload(int version, List<Move> moves) implements CustomPacketPayload {
    public static final Type<MovesPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "animations"));
    public static final StreamCodec<FriendlyByteBuf, MovesPayload> CODEC = CustomPacketPayload.codec(MovesPayload::write, MovesPayload::read);
    public static final int VERSION = 1;

    private static final int MAX_MOVES = 1024;
    private static final int MAX_KEYS = 8192;

    private static MovesPayload read(FriendlyByteBuf buf) {
        int version = buf.readVarInt();
        List<Move> moves = new ArrayList<>();
        if (version == VERSION) {
            int count = counted(buf, MAX_MOVES);
            for (int i = 0; i < count; i++) {
                float length = buf.readFloat();
                int end = buf.readByte();
                Move.Channel[] channels = new Move.Channel[Move.BONES * 2];
                int bones = counted(buf, Move.BONES);
                for (int b = 0; b < bones; b++) {
                    int bone = buf.readByte();
                    if (bone < 0 || bone >= Move.BONES) {
                        throw new IllegalArgumentException("Flint animation with a bone " + bone);
                    }
                    channels[bone * 2] = channel(buf);
                    channels[bone * 2 + 1] = channel(buf);
                }
                moves.add(new Move(length, end, channels));
            }
        }
        buf.skipBytes(buf.readableBytes());
        return new MovesPayload(version, moves);
    }

    private static int counted(FriendlyByteBuf buf, int max) {
        int count = buf.readVarInt();
        if (count < 0 || count > max) {
            throw new IllegalArgumentException("Flint animations with " + count + " of something there are at most " + max + " of");
        }
        return count;
    }

    private static Move.Channel channel(FriendlyByteBuf buf) {
        int count = counted(buf, MAX_KEYS);
        if (count == 0) {
            return null;
        }
        Move.Channel c = new Move.Channel(new float[count], new float[count][3], new float[count][3], new boolean[count]);
        for (int i = 0; i < count; i++) {
            c.at()[i] = buf.readFloat();
            for (float[] side : new float[][] {c.before()[i], c.after()[i]}) {
                for (int axis = 0; axis < 3; axis++) {
                    side[axis] = buf.readFloat();
                }
            }
            c.smooth()[i] = buf.readBoolean();
        }
        return c;
    }

    /** Only the server sends these. */
    private void write(FriendlyByteBuf buf) {
        throw new UnsupportedOperationException("flint:animations comes from the server");
    }

    @Override
    public Type<MovesPayload> type() {
        return TYPE;
    }
}
