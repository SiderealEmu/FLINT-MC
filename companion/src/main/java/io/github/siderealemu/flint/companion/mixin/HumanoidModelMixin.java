package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.BodyPose;
import io.github.siderealemu.flint.companion.PoseAccess;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.renderer.entity.state.HumanoidRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Players' bodies, and the armour on them, stand as their animation has it. */
@Mixin(HumanoidModel.class)
public abstract class HumanoidModelMixin {
    /** Whether it has no head and arms, for a player who sees their own body. */
    @Unique
    private boolean flint$less;

    @Inject(method = "setupAnim(Lnet/minecraft/client/renderer/entity/state/HumanoidRenderState;)V", at = @At("TAIL"))
    private void flint$animate(HumanoidRenderState state, CallbackInfo ci) {
        PoseAccess access = state instanceof PoseAccess a ? a : null;
        HumanoidModel<?> model = (HumanoidModel<?>) (Object) this;
        BodyPose pose = access == null ? null : access.flint$pose();
        if (pose != null) {
            pose.apply(model);
        }
        // (One model draws all players, and the game does not see to every part of it anew.)
        boolean own = access != null && access.flint$own();
        if (own || flint$less) {
            model.head.visible = !own;
            model.rightArm.visible = !own;
            model.leftArm.visible = !own;
            flint$less = own;
        }
    }
}
