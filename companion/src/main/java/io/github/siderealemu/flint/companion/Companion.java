package io.github.siderealemu.flint.companion;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * The Flint companion mod. A Flint server shows the blocks its plugins add as spare note
 * block states, so that a game with nothing installed can show them through the server's
 * resource pack; such a game digs them, hears them and lights them as note blocks, and the
 * server makes up for that as well as it can. With this mod the game learns from the server
 * which states are which plugin blocks and treats them as those blocks: their own digging
 * time with the right tools, their own sounds and their own light. Nothing changes on any
 * other server, and the mod adds nothing to the game's registries.
 */
public final class Companion {
    /** The version of the server's block table this mod reads. */
    public static final int VERSION = 1;

    private static final Logger LOG = LoggerFactory.getLogger("Flint companion");
    /** The states that carry a plugin block now, to forget them again. */
    private static final List<BlockState> CARRIERS = new ArrayList<>();

    private Companion() {
    }

    /** The plugin block a state carries on this server, or null. */
    public static FlintBlock of(BlockState state) {
        return ((StateAccess) state).flint$block();
    }

    /** The codec of one of the server's payloads, or null for any other. */
    public static StreamCodec<?, ?> codec(Identifier id) {
        if (id.equals(BlocksPayload.TYPE.id())) {
            return BlocksPayload.CODEC;
        }
        if (id.equals(HelloPayload.TYPE.id())) {
            return HelloPayload.CODEC;
        }
        return null;
    }

    /** Forget the blocks of the last server (a new connection begins). */
    public static void forget() {
        for (BlockState state : CARRIERS) {
            ((StateAccess) state).flint$setBlock(null);
        }
        CARRIERS.clear();
    }

    /** Take the server's table. False when it is of a version this mod cannot read. */
    public static boolean take(BlocksPayload table) {
        forget();
        if (table.version() != VERSION) {
            LOG.warn("The server describes its plugin blocks in table version {}; this mod reads version {}. Update the mod to dig them at their own speed.", table.version(), VERSION);
            return false;
        }
        for (BlocksPayload.Entry e : table.blocks()) {
            BlockState carrier = Block.stateById(e.carrier());
            BlockState template = Block.stateById(e.template());
            // Plugin blocks only ever ride on note block states, and are made from vanilla blocks.
            if (!carrier.is(Blocks.NOTE_BLOCK) || template.is(Blocks.NOTE_BLOCK) || of(carrier) != null) {
                LOG.warn("Skipping plugin block {}: state {} cannot carry it", e.id(), e.carrier());
                continue;
            }
            BlockState witness = e.witness() < 0 ? null : Block.stateById(e.witness());
            float hardness = e.hardness() < 0 ? -1.0F : e.hardness();
            ((StateAccess) carrier).flint$setBlock(new FlintBlock(e.id(), template, hardness, Math.min(e.light(), 15), e.tool(), witness, e.requiresTool()));
            CARRIERS.add(carrier);
        }
        LOG.info("The server has {} plugin blocks", CARRIERS.size());
        return true;
    }
}
