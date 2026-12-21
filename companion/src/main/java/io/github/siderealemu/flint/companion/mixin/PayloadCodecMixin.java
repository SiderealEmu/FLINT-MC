package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Companion;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.Identifier;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * The game reads and writes the server's payloads ({@code flint:blocks}, {@code flint:hello})
 * instead of discarding them as unknown. This is the codec every custom payload channel
 * goes through ({@code CustomPacketPayload.codec}).
 */
@Mixin(targets = "net.minecraft.network.protocol.common.custom.CustomPacketPayload$1")
public abstract class PayloadCodecMixin {
    @SuppressWarnings({"rawtypes", "unchecked"})
    @Inject(method = "findCodec(Lnet/minecraft/resources/Identifier;)Lnet/minecraft/network/codec/StreamCodec;", at = @At("HEAD"), cancellable = true)
    private void flint$codec(Identifier id, CallbackInfoReturnable cir) {
        StreamCodec<?, ?> codec = Companion.codec(id);
        if (codec != null) {
            cir.setReturnValue(codec);
        }
    }
}
