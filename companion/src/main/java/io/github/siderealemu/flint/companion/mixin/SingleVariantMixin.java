package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Edges;
import java.util.List;
import net.minecraft.client.renderer.block.dispatch.BlockStateModelPart;
import net.minecraft.client.renderer.block.dispatch.SingleVariant;
import net.minecraft.util.RandomSource;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** A block with edges is drawn by what is beside it. (The game, Sodium and the loaders all ask here for what to draw.) */
@Mixin(SingleVariant.class)
public abstract class SingleVariantMixin {
    @Shadow
    @Final
    private BlockStateModelPart model;

    @Inject(method = "collectParts(Lnet/minecraft/util/RandomSource;Ljava/util/List;)V", at = @At("HEAD"), cancellable = true)
    private void flint$edges(RandomSource random, List<BlockStateModelPart> parts, CallbackInfo ci) {
        if (model instanceof Edges edges) {
            parts.add(edges.here());
            ci.cancel();
        }
    }
}
