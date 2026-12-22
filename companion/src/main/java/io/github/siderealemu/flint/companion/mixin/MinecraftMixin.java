package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.Looks;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Leaving a server takes its look away. */
@Mixin(Minecraft.class)
public abstract class MinecraftMixin {
    @Inject(method = "disconnect(Lnet/minecraft/client/gui/screens/Screen;ZZ)V", at = @At("TAIL"))
    private void flint$left(Screen next, boolean keepPacks, boolean quiet, CallbackInfo ci) {
        Looks.stop();
    }
}
