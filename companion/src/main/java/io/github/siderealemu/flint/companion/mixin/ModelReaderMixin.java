package io.github.siderealemu.flint.companion.mixin;

import com.google.gson.JsonDeserializationContext;
import com.google.gson.JsonObject;
import com.llamalad7.mixinextras.injector.ModifyReturnValue;
import io.github.siderealemu.flint.companion.Edges;
import net.minecraft.client.resources.model.geometry.UnbakedGeometry;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;

/** Models can have edges that are left out beside the same block. */
@Mixin(targets = "net.minecraft.client.resources.model.cuboid.CuboidModel$Deserializer")
public abstract class ModelReaderMixin {
    @ModifyReturnValue(method = "getElements(Lcom/google/gson/JsonDeserializationContext;Lcom/google/gson/JsonObject;)Lnet/minecraft/client/resources/model/geometry/UnbakedGeometry;", at = @At("RETURN"))
    private UnbakedGeometry flint$edges(UnbakedGeometry original, JsonDeserializationContext context, JsonObject model) {
        return Edges.read(original, context, model);
    }
}
