package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.MovePayload;
import io.github.siderealemu.flint.companion.Moves;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** In play the server says which animation a player begins. */
@Mixin(ClientPacketListener.class)
public abstract class PlayPacketsMixin {
    @Inject(method = "handleCustomPayload(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload;)V", at = @At("HEAD"), cancellable = true)
    private void flint$payload(CustomPacketPayload payload, CallbackInfo ci) {
        if (payload instanceof MovePayload play) {
            Moves.play(play);
            ci.cancel();
        }
    }
}
