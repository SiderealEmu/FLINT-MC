package io.github.siderealemu.flint.companion;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

/**
 * The table of plugin blocks a Flint server sends while a player joins ({@code flint:blocks}).
 * The version, the number of blocks, and for each block its id, the state the game is shown
 * (in version 1 always a note block's, in version 2 a note block's or a leaf block's), the vanilla state it is made from, its hardness, its light, its
 * tool, its tool-material witness (-1 for none) and whether it needs the right tool. A table
 * of a version this mod does not know is skipped unread.
 */
public record BlocksPayload(int version, List<Entry> blocks) implements CustomPacketPayload {
    public static final Type<BlocksPayload> TYPE = new Type<>(Identifier.fromNamespaceAndPath("flint", "blocks"));
    public static final StreamCodec<FriendlyByteBuf, BlocksPayload> CODEC = CustomPacketPayload.codec(BlocksPayload::write, BlocksPayload::read);

    /** The most blocks a table may hold (the server has about 1,500 states to carry them). */
    private static final int MAX_BLOCKS = 4096;

    public record Entry(String id, int carrier, int template, float hardness, int light, String tool, int witness, boolean requiresTool) {
    }

    private static BlocksPayload read(FriendlyByteBuf buf) {
        int version = buf.readVarInt();
        List<Entry> blocks = new ArrayList<>();
        if (Companion.reads(version)) {
            int count = buf.readVarInt();
            if (count < 0 || count > MAX_BLOCKS) {
                throw new IllegalArgumentException("Flint block table with " + count + " blocks");
            }
            for (int i = 0; i < count; i++) {
                blocks.add(new Entry(buf.readUtf(), buf.readVarInt(), buf.readVarInt(), buf.readFloat(), buf.readUnsignedByte(), buf.readUtf(), buf.readVarInt(), buf.readBoolean()));
            }
        }
        // A newer table, or one that has grown at its end: what is not understood is skipped.
        buf.skipBytes(buf.readableBytes());
        return new BlocksPayload(version, blocks);
    }

    private void write(FriendlyByteBuf buf) {
        buf.writeVarInt(version);
        buf.writeVarInt(blocks.size());
        for (Entry e : blocks) {
            buf.writeUtf(e.id());
            buf.writeVarInt(e.carrier());
            buf.writeVarInt(e.template());
            buf.writeFloat(e.hardness());
            buf.writeByte(e.light());
            buf.writeUtf(e.tool());
            buf.writeVarInt(e.witness());
            buf.writeBoolean(e.requiresTool());
        }
    }

    @Override
    public Type<BlocksPayload> type() {
        return TYPE;
    }
}
