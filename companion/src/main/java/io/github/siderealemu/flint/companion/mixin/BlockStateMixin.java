package io.github.siderealemu.flint.companion.mixin;

import com.llamalad7.mixinextras.injector.ModifyReturnValue;
import io.github.siderealemu.flint.companion.Edges;
import io.github.siderealemu.flint.companion.FlintBlock;
import io.github.siderealemu.flint.companion.StateAccess;
import java.util.Optional;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.block.sounds.BlockSoundSet;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.VoxelShape;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * A state that carries a plugin block answers with that block's hardness, tool
 * needs, light, sounds and shape. Vanilla's digging ({@code getDestroyProgress}), lighting and
 * sounds then work it out as for any block. (The getters are hot: the light engine asks for
 * every block it looks at, so they only swap the answer, allocating nothing.)
 */
@Mixin(BlockBehaviour.BlockStateBase.class)
public abstract class BlockStateMixin implements StateAccess {
    @Unique
    private FlintBlock flint$block;

    @Override
    public FlintBlock flint$block() {
        return flint$block;
    }

    @Override
    public void flint$setBlock(FlintBlock block) {
        flint$block = block;
    }

    @ModifyReturnValue(method = "getDestroySpeed(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)F", at = @At("RETURN"))
    private float flint$hardness(float original) {
        FlintBlock block = flint$block;
        return block != null ? block.hardness() : original;
    }

    @ModifyReturnValue(method = "requiresCorrectToolForDrops()Z", at = @At("RETURN"))
    private boolean flint$needsTool(boolean original) {
        FlintBlock block = flint$block;
        return block != null ? block.requiresTool() : original;
    }

    @ModifyReturnValue(method = "getLightEmission()I", at = @At("RETURN"))
    private int flint$light(int original) {
        FlintBlock block = flint$block;
        return block != null ? block.light() : original;
    }

    @ModifyReturnValue(method = "getSounds()Ljava/util/Optional;", at = @At("RETURN"))
    private Optional<ResourceKey<BlockSoundSet>> flint$sounds(Optional<ResourceKey<BlockSoundSet>> original) {
        FlintBlock block = flint$block;
        return block != null ? block.template().getSounds() : original;
    }

    @ModifyReturnValue(method = "getShape(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;", at = @At("RETURN"))
    private VoxelShape flint$outline(VoxelShape original) {
        FlintBlock block = flint$block;
        return block != null && block.outline() != null ? block.outline() : original;
    }

    @ModifyReturnValue(
        method = {
            "getCollisionShape(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/phys/shapes/VoxelShape;",
            "getCollisionShape(Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/phys/shapes/CollisionContext;)Lnet/minecraft/world/phys/shapes/VoxelShape;"
        },
        at = @At("RETURN"))
    private VoxelShape flint$collision(VoxelShape original) {
        FlintBlock block = flint$block;
        return block != null && block.collision() != null ? block.collision() : original;
    }

    /** (The game looks for blocks that reach out of their place only among those that say so.) */
    @ModifyReturnValue(method = "hasLargeCollisionShape()Z", at = @At("RETURN"))
    private boolean flint$reachesOut(boolean original) {
        FlintBlock block = flint$block;
        return block != null && block.collision() != null ? !block.collision().isEmpty() && block.collision().max(Direction.Axis.Y) > 1.0 : original;
    }

    /** (Whatever draws the land asks for a block's seed right before its model, on the same thread.) */
    @Inject(method = "getSeed(Lnet/minecraft/core/BlockPos;)J", at = @At("HEAD"))
    private void flint$drawing(BlockPos pos, CallbackInfoReturnable<Long> cir) {
        Edges.drawing((BlockState) (Object) this, pos);
    }
}
