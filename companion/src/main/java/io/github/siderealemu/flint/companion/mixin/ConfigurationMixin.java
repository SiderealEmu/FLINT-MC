package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Companion;
import io.github.siderealemu.flint.companion.Moves;
import io.github.siderealemu.flint.companion.OwnBody;
import io.github.siderealemu.flint.companion.WalkOn;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientConfigurationPacketListenerImpl;
import net.minecraft.client.multiplayer.CommonListenerCookie;
import net.minecraft.network.Connection;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Every new connection starts without what the last server said.
 */
@Mixin(ClientConfigurationPacketListenerImpl.class)
public abstract class ConfigurationMixin {
    @Inject(method = "<init>(Lnet/minecraft/client/Minecraft;Lnet/minecraft/network/Connection;Lnet/minecraft/client/multiplayer/CommonListenerCookie;)V", at = @At("TAIL"))
    private void flint$begin(Minecraft minecraft, Connection connection, CommonListenerCookie cookie, CallbackInfo ci) {
        Companion.forget();
        Moves.forget();
        OwnBody.forget();
        WalkOn.forget();
    }
}
