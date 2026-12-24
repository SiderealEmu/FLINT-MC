package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.BodyPose;
import io.github.siderealemu.flint.companion.Move;
import io.github.siderealemu.flint.companion.Moves;
import io.github.siderealemu.flint.companion.PoseAccess;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.renderer.entity.player.AvatarRenderer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.world.entity.Avatar;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The pose of a player's animation is looked up when the player is about to be drawn. */
@Mixin(AvatarRenderer.class)
public abstract class AvatarRendererMixin {
    @Inject(method = "extractRenderState(Lnet/minecraft/world/entity/Avatar;Lnet/minecraft/client/renderer/entity/state/AvatarRenderState;F)V", at = @At("TAIL"))
    private void flint$pose(Avatar entity, AvatarRenderState state, float partialTicks, CallbackInfo ci) {
        BodyPose pose = Moves.of(entity.getId(), state.mainArm);
        ((PoseAccess) state).flint$setPose(pose);
        ((PoseAccess) state).flint$setOwn(false);
        // The game's own swing would pull at the body too. (A player who only sees their hand
        // keeps it, unless the animation has something for the hand.)
        if (pose != null && pose.has(Move.RIGHT_ARM) && (pose.has(Move.VIEW) || !(entity instanceof LocalPlayer))) {
            state.currentSwing = null;
        }
    }
}
