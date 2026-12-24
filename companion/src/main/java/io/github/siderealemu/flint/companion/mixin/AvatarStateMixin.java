package io.github.siderealemu.flint.companion.mixin;

import io.github.siderealemu.flint.companion.BodyPose;
import io.github.siderealemu.flint.companion.PoseAccess;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;

/** A player as it is about to be drawn also has the pose of the animation it is in. */
@Mixin(AvatarRenderState.class)
public abstract class AvatarStateMixin implements PoseAccess {
    @Unique
    private BodyPose flint$pose;
    @Unique
    private boolean flint$own;

    @Override
    public BodyPose flint$pose() {
        return flint$pose;
    }

    @Override
    public void flint$setPose(BodyPose pose) {
        flint$pose = pose;
    }

    @Override
    public boolean flint$own() {
        return flint$own;
    }

    @Override
    public void flint$setOwn(boolean own) {
        flint$own = own;
    }
}
