package io.github.siderealemu.flint.companion;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BedBlock;
import net.minecraft.world.level.block.ButtonBlock;
import net.minecraft.world.level.block.ChainBlock;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.FenceGateBlock;
import net.minecraft.world.level.block.GrowingPlantHeadBlock;
import net.minecraft.world.level.block.IronBarsBlock;
import net.minecraft.world.level.block.LanternBlock;
import net.minecraft.world.level.block.LeavesBlock;
import net.minecraft.world.level.block.LightningRodBlock;
import net.minecraft.world.level.block.SaplingBlock;
import net.minecraft.world.level.block.ShelfBlock;
import net.minecraft.world.level.block.SlabBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.TripWireHookBlock;
import net.minecraft.world.level.block.WallBlock;
import net.minecraft.world.level.block.WeightedPressurePlateBlock;
import net.minecraft.world.level.block.state.BlockState;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * The Flint companion mod. A Flint server shows the blocks its plugins add as spare states
 * of vanilla blocks (note blocks; leaves for blocks that light goes through; lightning
 * rods and sculk sensors for blocks of those shapes; sugar canes, saplings and tripwires
 * for plants), so that a game with nothing installed can show them through the server's
 * resource pack. Such a game digs them, hears them and lights them as those vanilla
 * blocks, and the server makes up for that as well as it can. With this mod the game
 * learns from the server which states are which plugin blocks and treats them as those
 * blocks: their own digging time with the right tools, their own sounds and their own
 * light. Nothing changes on any other server, and the mod adds nothing to the game's
 * registries.
 */
public final class Companion {
    /**
     * The newest version of the server's block table this mod reads. Version 1 has only note
     * block states in it, version 2 the states of leaves too, version 3 those of lightning
     * rods and sculk sensors as well, version 4 those of sugar canes, saplings and tripwires,
     * version 5 those of waxed copper stairs and slabs, version 6 those of doors, trapdoors and
     * fence gates, version 7 those of walls and copper bars, version 8 those of weighted pressure
     * plates, tied tripwires and kelp, version 9 those of the tips of vines, waxed copper chains and
     * lanterns, and shelves, version 10 those of buttons and tripwire hooks, version 11 those of
     * beds; they are laid out the same.
     */
    public static final int VERSION = 11;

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

    /** Forget the blocks of the last server (a new connection begins). */
    public static void forget() {
        for (BlockState state : CARRIERS) {
            ((StateAccess) state).flint$setBlock(null);
        }
        CARRIERS.clear();
    }

    /** Whether this mod reads a version of the table. */
    public static boolean reads(int version) {
        return version >= 1 && version <= VERSION;
    }

    /** Whether plugin blocks may ride on the states of this block. */
    private static boolean carries(BlockState state) {
        Block block = state.getBlock();
        return state.is(Blocks.NOTE_BLOCK) || block instanceof LeavesBlock || block instanceof LightningRodBlock || state.is(Blocks.SCULK_SENSOR)
            || state.is(Blocks.SUGAR_CANE) || block instanceof SaplingBlock || state.is(Blocks.TRIPWIRE) || block instanceof StairBlock
            || block instanceof SlabBlock || block instanceof DoorBlock || block instanceof TrapDoorBlock || block instanceof FenceGateBlock
            || block instanceof WallBlock || block instanceof IronBarsBlock || block instanceof WeightedPressurePlateBlock
            || block instanceof GrowingPlantHeadBlock || block instanceof ChainBlock || block instanceof LanternBlock || block instanceof ShelfBlock
            || block instanceof ButtonBlock || block instanceof TripWireHookBlock || block instanceof BedBlock;
    }

    /** Take the server's table. False when it is of a version this mod cannot read. */
    public static boolean take(BlocksPayload table) {
        forget();
        if (!reads(table.version())) {
            LOG.warn("The server describes its plugin blocks in table version {}; this mod reads up to version {}. Update the mod to dig them at their own speed.", table.version(), VERSION);
            return false;
        }
        for (BlocksPayload.Entry e : table.blocks()) {
            BlockState carrier = Block.stateById(e.carrier());
            BlockState template = Block.stateById(e.template());
            // (And plugin blocks are made from vanilla blocks that carry none.)
            if (!carries(carrier) || carries(template) || of(carrier) != null) {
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
