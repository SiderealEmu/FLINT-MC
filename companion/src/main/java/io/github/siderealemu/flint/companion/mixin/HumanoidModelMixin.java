package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.BodyPose;
import io.github.siderealemu.flint.companion.PoseAccess;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.renderer.entity.state.HumanoidRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Players' bodies, and the armour on them, stand as their animation has it. */
@Mixin(HumanoidModel.class)
public abstract class HumanoidModelMixin {
    @Inject(method = "setupAnim(Lnet/minecraft/client/renderer/entity/state/HumanoidRenderState;)V", at = @At("TAIL"))
    private void flint$animate(HumanoidRenderState state, CallbackInfo ci) {
        BodyPose pose = state instanceof PoseAccess access ? access.flint$pose() : null;
        if (pose != null) {
            pose.apply((HumanoidModel<?>) (Object) this);
        }
    }
}
