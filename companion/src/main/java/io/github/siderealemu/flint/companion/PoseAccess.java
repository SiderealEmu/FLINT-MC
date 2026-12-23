package io.github.siderealemu.flint.companion;

/** What a player's render state carries of the animation it is in. */
public interface PoseAccess {
    /** Null when there is none. */
    BodyPose flint$pose();

    void flint$setPose(BodyPose pose);
}
