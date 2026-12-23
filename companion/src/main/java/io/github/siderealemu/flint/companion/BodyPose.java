package io.github.siderealemu.flint.companion;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.math.Axis;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.model.geom.ModelPart;
import org.joml.Matrix3f;
import org.joml.Vector3f;

/**
 * How a player's bones stand at one moment of an animation, and how much each counts over what
 * the game makes of it. Turns are Bedrock's (degrees, about z, then y, then x), which are those of
 * the game's model parts; places have y up, which the model has down.
 */
public final class BodyPose {
    private static final float RAD = (float) (Math.PI / 180.0);

    final float[][] turn = new float[Move.BONES][3];
    final float[][] place = new float[Move.BONES][3];
    final float[] weight = new float[Move.BONES];

    /** Whether it has a say over a bone. */
    public boolean has(int bone) {
        return weight[bone] > 0.001F;
    }

    public float weight(int bone) {
        return weight[bone];
    }

    /** The same for someone whose right is left. */
    BodyPose mirrored() {
        BodyPose out = new BodyPose();
        int[] other = {Move.ROOT, Move.WAIST, Move.HEAD, Move.LEFT_ARM, Move.RIGHT_ARM, Move.LEFT_LEG, Move.RIGHT_LEG, Move.VIEW};
        for (int b = 0; b < Move.BONES; b++) {
            float[] t = turn[other[b]];
            float[] p = place[other[b]];
            out.turn[b] = new float[] {t[0], -t[1], -t[2]};
            out.place[b] = new float[] {-p[0], p[1], p[2]};
            out.weight[b] = weight[other[b]];
        }
        return out;
    }

    /** Move the parts of a model that stands as the game has it. */
    public void apply(HumanoidModel<?> model) {
        ModelPart[] limbs = {model.head, model.rightArm, model.leftArm, model.rightLeg, model.leftLeg};
        for (int i = 0; i < limbs.length; i++) {
            int bone = Move.HEAD + i;
            if (!has(bone)) {
                continue;
            }
            ModelPart part = limbs[i];
            float w = weight[bone];
            float[] t = turn[bone];
            if (bone == Move.HEAD) {
                // It goes on looking.
                part.xRot += t[0] * RAD * w;
                part.yRot += t[1] * RAD * w;
                part.zRot += t[2] * RAD * w;
            } else {
                part.xRot += (t[0] * RAD - part.xRot) * w;
                part.yRot += (t[1] * RAD - part.yRot) * w;
                part.zRot += (t[2] * RAD - part.zRot) * w;
            }
            part.x += place[bone][0] * w;
            part.y -= place[bone][1] * w;
            part.z += place[bone][2] * w;
        }
        around(Move.WAIST, 12.0F, model.head, model.body, model.rightArm, model.leftArm);
        around(Move.ROOT, 24.0F, model.head, model.body, model.rightArm, model.leftArm, model.rightLeg, model.leftLeg);
    }

    /** Turn parts round a point this far below the neck, and move them. */
    private void around(int bone, float pivot, ModelPart... parts) {
        if (!has(bone)) {
            return;
        }
        float w = weight[bone];
        float[] t = turn[bone];
        Matrix3f by = new Matrix3f().rotationZYX(t[2] * RAD * w, t[1] * RAD * w, t[0] * RAD * w);
        Vector3f v = new Vector3f();
        Matrix3f own = new Matrix3f();
        for (ModelPart part : parts) {
            by.transform(v.set(part.x, part.y - pivot, part.z));
            part.x = v.x + place[bone][0] * w;
            part.y = v.y + pivot - place[bone][1] * w;
            part.z = v.z + place[bone][2] * w;
            by.mul(own.rotationZYX(part.zRot, part.yRot, part.xRot), own).getEulerAnglesZYX(v);
            part.xRot = v.x;
            part.yRot = v.y;
            part.zRot = v.z;
        }
    }

    /**
     * Turn and move the hand the player sees through their own eyes. The bone's axes are the
     * body's (x to the left, y up, z to the back), and it turns round where the item is held.
     */
    public void applyView(PoseStack stack, boolean left) {
        float w = weight[Move.VIEW];
        float[] t = turn[Move.VIEW];
        float[] p = place[Move.VIEW];
        float x = left ? -0.56F : 0.56F;
        stack.translate(x - p[0] / 16.0F * w, -0.52F + p[1] / 16.0F * w, -0.72F + p[2] / 16.0F * w);
        stack.rotateDegrees(Axis.ZP, t[2] * w);
        stack.rotateDegrees(Axis.YP, -t[1] * w);
        stack.rotateDegrees(Axis.XP, -t[0] * w);
        stack.translate(-x, 0.52F, 0.72F);
    }
}
