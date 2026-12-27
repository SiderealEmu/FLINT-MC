package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.MovePayload;
import io.github.siderealemu.flint.companion.Moves;
import io.github.siderealemu.flint.companion.OwnBody;
import io.github.siderealemu.flint.companion.OwnBodyPayload;
import io.github.siderealemu.flint.companion.WalkOnPayload;
import net.minecraft.client.gui.screens.LevelLoadingScreen;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * In play the server says which animation a player begins, whether one sees one's own body, and when one
 * walks on into another dimension.
 */
@Mixin(ClientPacketListener.class)
public abstract class PlayPacketsMixin {
    @Unique
    private boolean flint$walksOn;

    @Inject(method = "handleCustomPayload(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload;)V", at = @At("HEAD"), cancellable = true)
    private void flint$payload(CustomPacketPayload payload, CallbackInfo ci) {
        if (payload instanceof MovePayload play) {
            Moves.play(play);
            ci.cancel();
        } else if (payload instanceof OwnBodyPayload body) {
            OwnBody.take(body);
            ci.cancel();
        } else if (payload instanceof WalkOnPayload) {
            flint$walksOn = true;
            ci.cancel();
        }
    }

    /** (The game goes on waiting for the land and says when it is there: only its screen is left out.) */
    @Inject(
        method = "startWaitingForNewLevel(Lnet/minecraft/client/player/LocalPlayer;Lnet/minecraft/client/multiplayer/ClientLevel;Lnet/minecraft/client/gui/screens/LevelLoadingScreen$Reason;)V",
        at = @At(value = "INVOKE", target = "Lnet/minecraft/client/multiplayer/LevelLoadTracker;startClientLoad(Lnet/minecraft/client/player/LocalPlayer;Lnet/minecraft/client/multiplayer/ClientLevel;)V", shift = At.Shift.AFTER),
        cancellable = true
    )
    private void flint$noScreen(LocalPlayer player, ClientLevel level, LevelLoadingScreen.Reason reason, CallbackInfo ci) {
        if (flint$walksOn) {
            flint$walksOn = false;
            ci.cancel();
        }
    }
}
