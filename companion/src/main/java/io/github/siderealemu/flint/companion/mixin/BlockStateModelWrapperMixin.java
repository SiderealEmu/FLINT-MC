package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Edges;
import net.minecraft.client.renderer.block.BlockModelRenderState;
import net.minecraft.client.renderer.block.model.BlockDisplayContext;
import net.minecraft.client.renderer.block.model.BlockStateModelWrapper;
import net.minecraft.world.level.block.state.BlockState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Blocks that stand nowhere in the world (in displays, in a mob's hands) have all their edges. */
@Mixin(BlockStateModelWrapper.class)
public abstract class BlockStateModelWrapperMixin {
    @Inject(method = "update(Lnet/minecraft/client/renderer/block/BlockModelRenderState;Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/client/renderer/block/model/BlockDisplayContext;J)V", at = @At("HEAD"))
    private void flint$nowhere(BlockModelRenderState out, BlockState state, BlockDisplayContext context, long seed, CallbackInfo ci) {
        Edges.drawingNowhere();
    }
}
