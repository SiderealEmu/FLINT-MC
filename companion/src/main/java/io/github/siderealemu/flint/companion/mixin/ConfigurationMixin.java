package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.BlocksPayload;
import io.github.siderealemu.flint.companion.Companion;
import io.github.siderealemu.flint.companion.HelloPayload;
import io.github.siderealemu.flint.companion.LookPayload;
import io.github.siderealemu.flint.companion.Looks;
import io.github.siderealemu.flint.companion.Moves;
import io.github.siderealemu.flint.companion.MovesAnswerPayload;
import io.github.siderealemu.flint.companion.MovesPayload;
import io.github.siderealemu.flint.companion.OwnBody;
import io.github.siderealemu.flint.companion.OwnBodyPayload;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientConfigurationPacketListenerImpl;
import net.minecraft.client.multiplayer.CommonListenerCookie;
import net.minecraft.network.Connection;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * While joining, the server's table is taken and answered; every new connection starts
 * without the last server's blocks.
 */
@Mixin(ClientConfigurationPacketListenerImpl.class)
public abstract class ConfigurationMixin {
    @Inject(method = "<init>(Lnet/minecraft/client/Minecraft;Lnet/minecraft/network/Connection;Lnet/minecraft/client/multiplayer/CommonListenerCookie;)V", at = @At("TAIL"))
    private void flint$begin(Minecraft minecraft, Connection connection, CommonListenerCookie cookie, CallbackInfo ci) {
        Companion.forget();
        Moves.forget();
        OwnBody.forget();
    }

    @Inject(method = "handleCustomPayload(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload;)V", at = @At("HEAD"), cancellable = true)
    private void flint$payload(CustomPacketPayload payload, CallbackInfo ci) {
        if (payload instanceof BlocksPayload table) {
            if (Companion.take(table)) {
                ((ClientConfigurationPacketListenerImpl) (Object) this).send(new ServerboundCustomPayloadPacket(new HelloPayload(table.version())));
            }
            ci.cancel();
        } else if (payload instanceof LookPayload look) {
            Looks.take(look);
            ci.cancel();
        } else if (payload instanceof OwnBodyPayload body) {
            OwnBody.take(body);
            ci.cancel();
        } else if (payload instanceof MovesPayload moves) {
            if (Moves.take(moves)) {
                ((ClientConfigurationPacketListenerImpl) (Object) this).send(new ServerboundCustomPayloadPacket(new MovesAnswerPayload(moves.version())));
            }
            ci.cancel();
        }
    }
}
