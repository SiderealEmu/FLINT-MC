package io.github.siderealemu.flint.companion.mixin;

import com.llamalad7.mixinextras.injector.v2.WrapWithCondition;
import io.github.siderealemu.flint.companion.Companion;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

/** A plugin block does not do by itself what its carrier does (falling leaves, dripping rain, sparks). */
@Mixin(ClientLevel.class)
public abstract class ClientLevelMixin {
    @WrapWithCondition(
        method = "doAnimateTick(IIIILnet/minecraft/util/RandomSource;Lnet/minecraft/world/level/block/Block;Lnet/minecraft/core/BlockPos$MutableBlockPos;)V",
        at = @At(value = "INVOKE", target = "Lnet/minecraft/world/level/block/Block;animateTick(Lnet/minecraft/world/level/block/state/BlockState;Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/util/RandomSource;)V"))
    private boolean flint$animate(Block block, BlockState state, Level level, BlockPos pos, RandomSource random) {
        return Companion.of(state) == null;
    }
}
