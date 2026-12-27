package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Payloads;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientCommonPacketListenerImpl;
import net.minecraft.network.Connection;
import net.minecraft.network.protocol.PacketUtils;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * What the server tells the mod, while joining and in play. It is taken as the packet comes in:
 * NeoForge throws a player out for a payload that was not agreed on between two NeoForges, before
 * the game gets to look at it.
 */
@Mixin(ClientCommonPacketListenerImpl.class)
public abstract class PayloadsMixin {
    @Shadow
    @Final
    protected Minecraft minecraft;
    @Shadow
    @Final
    protected Connection connection;

    @Inject(method = "handleCustomPayload(Lnet/minecraft/network/protocol/common/ClientboundCustomPayloadPacket;)V", at = @At("HEAD"), cancellable = true)
    private void flint$payload(ClientboundCustomPayloadPacket packet, CallbackInfo ci) {
        if (Payloads.isOurs(packet.payload())) {
            // (As the game does: on the network's thread this puts the packet off and leaves.)
            PacketUtils.ensureRunningOnSameThread(packet, (ClientCommonPacketListenerImpl) (Object) this, minecraft.packetProcessor());
            Payloads.take(packet.payload(), connection);
            ci.cancel();
        }
    }
}
