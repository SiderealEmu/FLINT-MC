import com.mojang.brigadier.StringReader;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import net.minecraft.SharedConstants;
import net.minecraft.commands.arguments.item.ItemParser;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.TypedDataComponent;
import net.minecraft.network.HashedPatchMap;
import net.minecraft.network.HashedStack;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.HashOps;
import net.minecraft.world.item.ItemStack;

/**
 * What a client says of a stack when it clicks (`HashedStack`), worked out by vanilla. A line in, a line out (hex):
 *   give ITEM[COMPONENTS]   as in /give
 *   wire HEX                stacks as the server sends them, one behind the other; out come as many, with a space between
 *
 *   java -cp server.jar:libraries:. HashItems     (READY is said once it listens)
 */
public class HashItems {
    static RegistryAccess.Frozen ra;

    static void load() throws Exception {
        var repo = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaTrustedRepository();
        var pack = new net.minecraft.server.WorldLoader.PackConfig(repo, net.minecraft.world.level.WorldDataConfiguration.DEFAULT, false, true);
        var init = new net.minecraft.server.WorldLoader.InitConfig(pack, net.minecraft.commands.Commands.CommandSelection.DEDICATED,
            net.minecraft.server.permissions.LevelBasedPermissionSet.OWNER);
        java.util.concurrent.Executor ex = Runnable::run;
        ra = net.minecraft.server.WorldLoader.<Object, RegistryAccess.Frozen>load(init,
            ctx -> new net.minecraft.server.WorldLoader.DataLoadOutput<>(new Object(), ctx.datapackDimensions()),
            (rm, res, layers, d) -> {
                res.updateComponentsAndStaticRegistryTags();
                return layers.compositeAccess();
            },
            ex, ex).get();
    }

    static String hashed(ItemStack s, HashedPatchMap.HashGenerator hasher) {
        var b = new RegistryFriendlyByteBuf(Unpooled.buffer(), ra);
        HashedStack.STREAM_CODEC.encode(b, HashedStack.create(s, hasher));
        return ByteBufUtil.hexDump(b);
    }

    public static void main(String[] args) throws Exception {
        var out = System.out;  // (Vanilla makes it a log.)
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        load();
        var ops = ra.createSerializationContext(HashOps.CRC32C_INSTANCE);
        HashedPatchMap.HashGenerator hasher = (TypedDataComponent<?> c) -> c.encodeValue(ops).getOrThrow().asInt();
        var parser = new ItemParser(ra);
        var in = new BufferedReader(new InputStreamReader(System.in));
        out.println("READY");
        for (String line; (line = in.readLine()) != null; ) {
            try {
                if (line.startsWith("give ")) {
                    out.println(hashed(parser.parse(new StringReader(line.substring(5))).createItemStack(1), hasher));
                    continue;
                }
                var b = new RegistryFriendlyByteBuf(Unpooled.wrappedBuffer(ByteBufUtil.decodeHexDump(line.substring(5))), ra);
                var said = new StringBuilder();
                while (b.isReadable()) said.append(said.isEmpty() ? "" : " ").append(hashed(ItemStack.OPTIONAL_STREAM_CODEC.decode(b), hasher));
                out.println(said);
            } catch (Exception e) {
                out.println("ERROR " + e);
            }
        }
    }
}
