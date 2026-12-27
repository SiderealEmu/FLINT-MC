package io.github.siderealemu.flint.companion;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * The shapes of plugin blocks that are not quite those of the states that carry them
 * ({@code flint:shapes}): the version, a list of shapes (each a number of boxes, a box six floats
 * in blocks, its low corner and its high one), and for each such state its number, which of the
 * shapes is its outline and which one players run into. One of a version this mod does not know is
 * skipped unread.
 */
public record ShapesPayload(int version, List<Entry> blocks) implements CustomPacketPayload {
    public static final Type<ShapesPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "shapes"));
    public static final StreamCodec<FriendlyByteBuf, ShapesPayload> CODEC = CustomPacketPayload.codec(ShapesPayload::write, ShapesPayload::read);
    public static final int VERSION = 1;

    private static final int MAX_BLOCKS = 4096;
    private static final int MAX_BOXES = 64;

    public record Entry(int carrier, VoxelShape outline, VoxelShape collision) {
    }

    private static ShapesPayload read(FriendlyByteBuf buf) {
        int version = buf.readVarInt();
        List<Entry> blocks = new ArrayList<>();
        if (version == VERSION) {
            int count = counted(buf, 2 * MAX_BLOCKS);
            List<VoxelShape> shapes = new ArrayList<>(count);
            for (int i = 0; i < count; i++) {
                shapes.add(shape(buf));
            }
            int entries = counted(buf, MAX_BLOCKS);
            for (int i = 0; i < entries; i++) {
                blocks.add(new Entry(buf.readVarInt(), shapes.get(buf.readVarInt()), shapes.get(buf.readVarInt())));
            }
        }
        buf.skipBytes(buf.readableBytes());
        return new ShapesPayload(version, blocks);
    }

    private static int counted(FriendlyByteBuf buf, int max) {
        int count = buf.readVarInt();
        if (count < 0 || count > max) {
            throw new IllegalArgumentException("Flint shapes with " + count + " of something there are at most " + max + " of");
        }
        return count;
    }

    private static VoxelShape shape(FriendlyByteBuf buf) {
        VoxelShape shape = Shapes.empty();
        int boxes = counted(buf, MAX_BOXES);
        for (int i = 0; i < boxes; i++) {
            float x = buf.readFloat();
            float y = buf.readFloat();
            float z = buf.readFloat();
            shape = Shapes.or(shape, Shapes.box(x, y, z, buf.readFloat(), buf.readFloat(), buf.readFloat()));
        }
        return shape;
    }

    /** Only the server sends these. */
    private void write(FriendlyByteBuf buf) {
        throw new UnsupportedOperationException("flint:shapes comes from the server");
    }

    @Override
    public Type<ShapesPayload> type() {
        return TYPE;
    }
}
