package io.github.siderealemu.flint.companion.mixin;

import com.llamalad7.mixinextras.injector.ModifyReturnValue;
import io.github.siderealemu.flint.companion.Companion;
import io.github.siderealemu.flint.companion.FlintBlock;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.state.BlockState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

/** Tools rate a plugin block by its own tool and tool material, not the note block's. */
@Mixin(ItemStack.class)
public abstract class ItemStackMixin {
    @ModifyReturnValue(method = "getDestroySpeed(Lnet/minecraft/world/level/block/state/BlockState;)F", at = @At("RETURN"))
    private float flint$speed(float original, BlockState state) {
        FlintBlock block = Companion.of(state);
        return block != null ? block.speed((ItemStack) (Object) this) : original;
    }

    @ModifyReturnValue(method = "isCorrectToolForDrops(Lnet/minecraft/world/level/block/state/BlockState;)Z", at = @At("RETURN"))
    private boolean flint$rightTool(boolean original, BlockState state) {
        FlintBlock block = Companion.of(state);
        return block != null ? block.rightTool((ItemStack) (Object) this) : original;
    }
}
