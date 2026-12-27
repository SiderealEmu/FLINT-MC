package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.WalkOn;
import net.minecraft.client.multiplayer.ClientPacketListener;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Who walks on into another dimension sees no loading screen. */
@Mixin(ClientPacketListener.class)
public abstract class LoadingScreenMixin {
    /**
     * (The game goes on waiting for the land and says when it is there: only its screen is left out.
     * NeoForge has two methods of this name, and the one with the game's parameters only calls the
     * other: hence any of them that begins to wait.)
     */
    @Inject(
        method = "startWaitingForNewLevel*",
        at = @At(value = "INVOKE", target = "Lnet/minecraft/client/multiplayer/LevelLoadTracker;startClientLoad(Lnet/minecraft/client/player/LocalPlayer;Lnet/minecraft/client/multiplayer/ClientLevel;)V", shift = At.Shift.AFTER),
        cancellable = true
    )
    private void flint$noScreen(CallbackInfo ci) {
        if (WalkOn.now()) {
            ci.cancel();
        }
    }
}
