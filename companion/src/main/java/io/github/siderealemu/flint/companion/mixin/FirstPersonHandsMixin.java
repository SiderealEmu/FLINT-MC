package io.github.siderealemu.flint.companion.mixin;

import com.llamalad7.mixinextras.injector.wrapmethod.WrapMethod;
import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.mojang.blaze3d.vertex.PoseStack;
import io.github.siderealemu.flint.companion.BodyPose;
import io.github.siderealemu.flint.companion.Move;
import io.github.siderealemu.flint.companion.PoseAccess;
import net.minecraft.client.renderer.FirstPersonHandsAndItemsRenderer;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.state.level.FirstPersonHandsAndItemsRenderState;
import net.minecraft.client.renderer.state.level.PlayerRenderState;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.HumanoidArm;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;

/** The hand a player sees through their own eyes moves as their animation has it. */
@Mixin(FirstPersonHandsAndItemsRenderer.class)
public abstract class FirstPersonHandsMixin {
    @WrapMethod(method = "submitArmWithItem(Lnet/minecraft/client/renderer/state/level/PlayerRenderState;Lnet/minecraft/client/renderer/state/level/FirstPersonHandsAndItemsRenderState;FFLnet/minecraft/world/InteractionHand;FLnet/minecraft/world/item/ItemStack;FLcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/SubmitNodeCollector;I)V")
    private void flint$view(PlayerRenderState player, FirstPersonHandsAndItemsRenderState state, float partialTicks, float xRot, InteractionHand hand, float attack,
        ItemStack stack, float lowered, PoseStack poseStack, SubmitNodeCollector collector, int light, Operation<Void> original) {
        BodyPose pose = player.avatarRenderState instanceof PoseAccess access ? access.flint$pose() : null;
        if (pose == null || !pose.has(Move.VIEW) || hand != InteractionHand.MAIN_HAND) {
            original.call(player, state, partialTicks, xRot, hand, attack, stack, lowered, poseStack, collector, light);
            return;
        }
        poseStack.pushPose();
        pose.applyView(poseStack, player.avatarRenderState.mainArm == HumanoidArm.LEFT);
        // (The hand would also sink while the weapon recharges.)
        float still = 1.0F - pose.weight(Move.VIEW);
        original.call(player, state, partialTicks, xRot, hand, attack * still, stack, lowered * still, poseStack, collector, light);
        poseStack.popPose();
    }
}
