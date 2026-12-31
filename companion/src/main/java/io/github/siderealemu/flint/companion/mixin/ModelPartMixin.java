package io.github.siderealemu.flint.companion.mixin;

import com.llamalad7.mixinextras.injector.ModifyReturnValue;
import io.github.siderealemu.flint.companion.Edges;
import net.minecraft.client.renderer.block.dispatch.BlockStateModelPart;
import net.minecraft.client.resources.model.SimpleModelWrapper;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

/** A block's model that is ready, with edges or without. */
@Mixin(SimpleModelWrapper.class)
public abstract class ModelPartMixin {
    @ModifyReturnValue(method = "bake(Lnet/minecraft/client/resources/model/ModelBaker;Lnet/minecraft/resources/Identifier;Lnet/minecraft/client/renderer/block/dispatch/ModelState;)Lnet/minecraft/client/renderer/block/dispatch/BlockStateModelPart;", at = @At("RETURN"))
    private static BlockStateModelPart flint$edges(BlockStateModelPart original) {
        return Edges.of(original);
    }
}
