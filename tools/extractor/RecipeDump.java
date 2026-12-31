import io.netty.buffer.Unpooled;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.ByteArrayTag;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundUpdateRecipesPacket;
import net.minecraft.resources.RegistryOps;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.ItemStackTemplate;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.item.crafting.display.RecipeDisplayEntry;

/**
 * Dumps vanilla's recipes for Flint (src/assets/recipes.nbt.gz):
 *   recipes       every recipe as {id, recipe} where recipe is vanilla's own codec output (NBT),
 *                 so results carry components exactly as vanilla saves them
 *   displays      the recipe-book entries in display-id order: {recipe, entry, display} where entry
 *                 is the RecipeDisplayEntry as vanilla writes it on the wire and display its
 *                 RecipeDisplay alone (for place_ghost_recipe)
 *   update_recipes  the body of the update_recipes packet (item property sets, stonecutter list)
 *   stonecutter   recipe ids in the order the stonecutter screen lists them
 *   remainders    item -> crafting remainder (ItemStackTemplate codec)
 *
 *   java -cp server.jar:libraries:. RecipeDump out.nbt.gz
 */
public class RecipeDump {
    static RegistryAccess.Frozen ra;
    static RecipeManager recipes;

    static void load() throws Exception {
        var repo = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaTrustedRepository();
        var pack = new net.minecraft.server.WorldLoader.PackConfig(repo, net.minecraft.world.level.WorldDataConfiguration.DEFAULT, false, true);
        var init = new net.minecraft.server.WorldLoader.InitConfig(pack, net.minecraft.commands.Commands.CommandSelection.DEDICATED, net.minecraft.server.permissions.LevelBasedPermissionSet.OWNER);
        java.util.concurrent.Executor ex = Runnable::run;
        ra = net.minecraft.server.WorldLoader.<Object, RegistryAccess.Frozen>load(init,
            ctx -> new net.minecraft.server.WorldLoader.DataLoadOutput<>(new Object(), ctx.datapackDimensions()),
            (rm, res, layers, d) -> {
                res.updateComponentsAndStaticRegistryTags();
                recipes = res.getRecipeManager();
                return layers.compositeAccess();
            },
            ex, ex).get();
        recipes.finalizeRecipeLoading(FeatureFlags.DEFAULT_FLAGS);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        load();
        var ops = RegistryOps.create(NbtOps.INSTANCE, ra);
        CompoundTag out = new CompoundTag();

        ListTag list = new ListTag();
        for (var h : recipes.getRecipes()) {
            CompoundTag e = new CompoundTag();
            e.putString("id", h.id().identifier().toString());
            e.put("recipe", Recipe.DIRECT_CODEC.encodeStart(ops, h.value()).getOrThrow());
            list.add(e);
        }
        out.put("recipes", list);

        ListTag displays = new ListTag();
        for (int i = 0; ; i++) {
            var info = recipes.getRecipeFromDisplay(new net.minecraft.world.item.crafting.display.RecipeDisplayId(i));
            if (info == null) break;
            var buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), ra);
            RecipeDisplayEntry.STREAM_CODEC.encode(buf, info.display());
            byte[] b = new byte[buf.readableBytes()];
            buf.readBytes(b);
            var dbuf = new RegistryFriendlyByteBuf(Unpooled.buffer(), ra);
            net.minecraft.world.item.crafting.display.RecipeDisplay.STREAM_CODEC.encode(dbuf, info.display().display());
            byte[] d = new byte[dbuf.readableBytes()];
            dbuf.readBytes(d);
            CompoundTag e = new CompoundTag();
            e.putString("recipe", info.parent().id().identifier().toString());
            e.put("entry", new ByteArrayTag(b));
            e.put("display", new ByteArrayTag(d));
            displays.add(e);
        }
        out.put("displays", displays);

        var pk = new ClientboundUpdateRecipesPacket(recipes.getSynchronizedItemProperties(), recipes.getSynchronizedStonecutterRecipes());
        var buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), ra);
        ClientboundUpdateRecipesPacket.STREAM_CODEC.encode(buf, pk);
        byte[] b = new byte[buf.readableBytes()];
        buf.readBytes(b);
        out.put("update_recipes", new ByteArrayTag(b));

        ListTag sc = new ListTag();
        for (var e : recipes.getSynchronizedStonecutterRecipes().entries()) {
            sc.add(net.minecraft.nbt.StringTag.valueOf(e.recipe().recipe().orElseThrow().id().identifier().toString()));
        }
        out.put("stonecutter", sc);

        CompoundTag rem = new CompoundTag();
        for (var item : BuiltInRegistries.ITEM) {
            ItemStackTemplate t = item.getCraftingRemainder();
            if (t != null) rem.put(BuiltInRegistries.ITEM.getKey(item).toString(), ItemStackTemplate.CODEC.encodeStart(ops, t).getOrThrow());
        }
        out.put("remainders", rem);

        NbtIo.writeCompressed(out, Path.of(args[0]));
        System.out.println("recipes=" + list.size() + " displays=" + displays.size() + " stonecutter=" + sc.size() + " remainders=" + rem.size() + " update_recipes=" + b.length + " bytes");
    }
}
