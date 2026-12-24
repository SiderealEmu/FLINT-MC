package io.github.siderealemu.flint.companion;

import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.util.Mth;

/**
 * A player's own body, seen through their own eyes: on a server that wants it, whoever looks down
 * sees their chest and legs with what they wear on them. The head is left out, since the camera is
 * inside it, and so are the arms: the game goes on drawing the hand and what it holds in front of
 * the camera. Bedrock's part is in the server ({@code plugin::own_body}) and is made to look the
 * same, so a change here belongs there too.
 */
public final class OwnBody {
    /** How far behind the eyes the body stands, in blocks, so that one looks down its front. */
    private static final float BEHIND = 0.3F;
    /** A mod that does the same: players who have it keep it. */
    private static final boolean OTHER_MOD = isThere("dev.tr7zw.firstperson.FirstPersonModelCore");

    private static boolean shown;

    private OwnBody() {
    }

    /** What the server says. */
    public static void take(OwnBodyPayload payload) {
        shown = payload.version() == OwnBodyPayload.VERSION && payload.shown();
    }

    /** Forget what the last server said. */
    public static void forget() {
        shown = false;
    }

    /** Whether the player whose eyes the camera is in is drawn as well. */
    public static boolean isSeen(Camera camera) {
        if (!shown || OTHER_MOD || camera.isDetached()) {
            return false;
        }
        LocalPlayer player = Minecraft.getInstance().player;
        return player != null && camera.entity() == player && player.isAlive() && !player.isSpectator() && !player.isInvisible() && !player.isSleeping()
            // (Whoever lies in the water or the air looks along their body, and sees nothing of it.)
            && !player.isVisuallySwimming() && !player.isFallFlying() && !player.isAutoSpinAttack();
    }

    /** Make what is about to be drawn the body as its own eyes see it. */
    public static void prepare(EntityRenderState any, Camera camera) {
        if (!(any instanceof AvatarRenderState state)) {
            return;
        }
        ((PoseAccess) state).flint$setOwn(true);
        // Animations of plugins are for those who look on: here they would turn the body round the
        // eyes. (The hand has its own part of them.)
        ((PoseAccess) state).flint$setPose(null);
        // It stands straight below the eyes however far the head is turned.
        state.bodyRot = camera.yRot();
        state.yRot = 0.0F;
        float yaw = camera.yRot() * Mth.DEG_TO_RAD;
        state.x += Mth.sin(yaw) * BEHIND * state.scale;
        state.z -= Mth.cos(yaw) * BEHIND * state.scale;
        // What hangs on the head and the arms, or is only for others to see.
        state.headItem.clear();
        state.heldOnHead.clear();
        state.wornHeadType = null;
        state.rightHandItemState.clear();
        state.leftHandItemState.clear();
        state.currentSwing = null;
        state.parrotOnLeftShoulder = null;
        state.parrotOnRightShoulder = null;
        state.showExtraEars = false;
        state.showCape = false;
        state.arrowCount = 0;
        state.stingerCount = 0;
        state.nameTag = null;
        state.scoreText = null;
        state.displayFireAnimation = false;
        state.shadowPieces.clear();
    }

    private static boolean isThere(String type) {
        try {
            Class.forName(type, false, OwnBody.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }
}
