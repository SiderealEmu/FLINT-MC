package io.github.siderealemu.flint.companion;

import java.util.Optional;
import net.minecraft.core.HolderSet;
import net.minecraft.core.component.DataComponents;
import net.minecraft.tags.TagKey;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.Tool;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * A block a plugin on the Flint server adds, as the server described it. The game is shown
 * it as a spare state of a vanilla block (its carrier) that the server's resource pack gives
 * the plugin's look; this record tells the game the rest, the same facts the server digs by.
 *
 * @param id           the block's id, such as {@code gems:ruby_ore}
 * @param template     the vanilla block state it is made from: its sounds
 * @param hardness     how long it takes to dig (below 0: only a creative player breaks it)
 * @param light        the light it gives off, 0 to 15
 * @param tool         the tool whose {@code mineable/} tag it is in ("" for none)
 * @param witness      a vanilla block state in the same tool-material tags
 *                     ({@code needs_stone_tool}, {@code incorrect_for_wooden_tool} and the
 *                     like), or null when any tool will do
 * @param requiresTool whether only the right tool gets its drops (and digs at full speed)
 * @param outline      what one aims at and sees the edges of, or null when it is its carrier's
 * @param collision    what one runs into and stands on, or null when it is its carrier's
 */
public record FlintBlock(String id, BlockState template, float hardness, int light, String tool, BlockState witness, boolean requiresTool,
    VoxelShape outline, VoxelShape collision) {

    /** The same block with a shape of its own. */
    FlintBlock shaped(VoxelShape outline, VoxelShape collision) {
        return new FlintBlock(id, template, hardness, light, tool, witness, requiresTool, outline, collision);
    }

    /**
     * Whether the block is in a set of blocks that a tool's rule names. As on the server, a
     * plugin block is in its tool's {@code mineable/} tag and in the tool-material tags its
     * witness is in, and in no other set.
     */
    public boolean in(HolderSet<Block> set) {
        Optional<TagKey<Block>> key = set.unwrapKey();
        if (key.isEmpty()) {
            return false;
        }
        String path = key.get().location().getPath();
        if (path.startsWith("mineable/")) {
            return !tool.isEmpty() && path.substring("mineable/".length()).equals(tool);
        }
        if (path.startsWith("needs_") || path.startsWith("incorrect_for_")) {
            return witness != null && witness.is(key.get());
        }
        return false;
    }

    /** How fast an item digs the block: vanilla's {@code Tool.getMiningSpeed}. */
    public float speed(ItemStack stack) {
        Tool tool = stack.get(DataComponents.TOOL);
        if (tool == null) {
            return 1.0F;
        }
        for (Tool.Rule rule : tool.rules()) {
            if (rule.speed().isPresent() && in(rule.blocks())) {
                return rule.speed().get();
            }
        }
        return tool.defaultMiningSpeed();
    }

    /** Whether an item is the right tool for the block: vanilla's {@code Tool.isCorrectForDrops}. */
    public boolean rightTool(ItemStack stack) {
        Tool tool = stack.get(DataComponents.TOOL);
        if (tool == null) {
            return false;
        }
        for (Tool.Rule rule : tool.rules()) {
            if (rule.correctForDrops().isPresent() && in(rule.blocks())) {
                return rule.correctForDrops().get();
            }
        }
        return false;
    }
}
