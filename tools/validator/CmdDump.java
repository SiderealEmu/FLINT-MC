import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.builder.ArgumentBuilder;
import com.mojang.brigadier.tree.CommandNode;
import com.mojang.brigadier.tree.RootCommandNode;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.protocol.game.ClientboundCommandsPacket;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.permissions.*;

/** Dumps vanilla's dedicated-server command tree: the report JSON and the exact
 *  `commands` packet a player of each permission level 0..4 receives. */
public class CmdDump {
    static net.minecraft.commands.Commands COMMANDS;

    @SuppressWarnings({"unchecked", "rawtypes"})
    static void fill(CommandNode source, CommandNode target, Object filter, Map<CommandNode, CommandNode> converted) {
        for (Object o : source.getChildren()) {
            CommandNode child = (CommandNode) o;
            if (child.canUse(filter)) {
                ArgumentBuilder builder = child.createBuilder();
                if (builder.getRedirect() != null) builder.redirect(converted.get(builder.getRedirect()));
                CommandNode node = builder.build();
                converted.put(child, node);
                target.addChild(node);
                if (!child.getChildren().isEmpty()) fill(child, node, filter, converted);
            }
        }
    }

    @SuppressWarnings({"rawtypes"})
    static void order(CommandNode node, com.google.gson.JsonObject json, CommandNode root) {
        if (!json.has("children")) return;
        var kids = json.getAsJsonObject("children");
        var arr = new com.google.gson.JsonArray();
        for (Object o : node.getChildren()) {
            CommandNode c = (CommandNode) o;
            var cj = kids.getAsJsonObject(c.getName());
            order(c, cj, root);
            // The report leaves out redirects to the root (`execute ... run`).
            if (c.getRedirect() == root) cj.add("redirect", new com.google.gson.JsonArray());
            var pair = new com.google.gson.JsonArray();
            pair.add(c.getName());
            pair.add(cj);
            arr.add(pair);
        }
        json.add("children", arr);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var repo = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaTrustedRepository();
        var pack = new net.minecraft.server.WorldLoader.PackConfig(repo, net.minecraft.world.level.WorldDataConfiguration.DEFAULT, false, true);
        var init = new net.minecraft.server.WorldLoader.InitConfig(pack, net.minecraft.commands.Commands.CommandSelection.DEDICATED, LevelBasedPermissionSet.OWNER);
        java.util.concurrent.Executor ex = Runnable::run;
        net.minecraft.server.WorldLoader.<Object, RegistryAccess.Frozen>load(init,
            ctx -> new net.minecraft.server.WorldLoader.DataLoadOutput<>(new Object(), ctx.datapackDimensions()),
            (rm, res, layers, d) -> { COMMANDS = res.getCommands(); return layers.compositeAccess(); },
            ex, ex).get();
        Path out = Path.of(args[0]);
        Files.createDirectories(out);
        var box = COMMANDS.suggestionBox();
        var f = net.minecraft.commands.CommandBox.class.getDeclaredField("dispatcher");
        f.setAccessible(true);
        CommandDispatcher disp = (CommandDispatcher) f.get(box);
        // The report sorts children by name; Brigadier keeps them in registration order, which
        // decides the packet's node numbering. Rewrite each "children" object as an ordered
        // array of [name, node] pairs.
        var report = box.dumpReport().getAsJsonObject();
        order(disp.getRoot(), report, disp.getRoot());
        Files.writeString(out.resolve("commands_dedicated.json"), report.toString());
        PermissionSetSupplier none = () -> PermissionSet.NO_PERMISSIONS;
        var inspector = new ClientboundCommandsPacket.NodeInspector<PermissionSetSupplier>() {
            public boolean isExecutable(CommandNode<? extends PermissionSetSupplier> node) { return node.getCommand() != null; }
            public boolean isRestricted(CommandNode<? extends PermissionSetSupplier> node) {
                if (node instanceof RootCommandNode) return false;
                return !((java.util.function.Predicate) node.getRequirement()).test(none);
            }
        };
        for (int level = 0; level <= 4; level++) {
            final LevelBasedPermissionSet set = LevelBasedPermissionSet.forLevel(PermissionLevel.byId(level));
            PermissionSetSupplier filter = () -> set;
            RootCommandNode root = new RootCommandNode();
            Map<CommandNode, CommandNode> conv = new HashMap<>();
            conv.put(disp.getRoot(), root);
            fill(disp.getRoot(), root, filter, conv);
            var packet = new ClientboundCommandsPacket(root, (ClientboundCommandsPacket.NodeInspector) inspector);
            ByteBuf buf = new net.minecraft.network.FriendlyByteBuf(Unpooled.buffer());
            ClientboundCommandsPacket.STREAM_CODEC.encode(buf, packet);
            byte[] b = new byte[buf.readableBytes()];
            buf.readBytes(b);
            Files.write(out.resolve("commands_level" + level + ".bin"), b);
            System.out.println("level " + level + ": " + b.length + " bytes");
        }
    }
}
