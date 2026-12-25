// What vanilla's log says of data packs when a server starts with them, many packs in one go
// (a second a pack instead of twenty for a whole server), for comparing with Flint's log:
//   LoadPacks WORK_FOLDER PACK.zip...
// Each pack is alone with vanilla's own. The log goes to the console, "==== NAME" before each pack
// and "==== taken" or "==== refused" after it. Compile and run with the server's jar and libraries;
// load_packs.py does all of it.
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.Executor;
import net.minecraft.SharedConstants;
import net.minecraft.commands.Commands;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.*;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.*;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.validation.DirectoryValidator;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public class LoadPacks {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Bootstrap.validate();
        Logger log = LoggerFactory.getLogger("LoadPacks");
        for (String arg : Arrays.asList(args).subList(1, args.length)) {
            Path pack = Path.of(arg);
            String name = pack.getFileName().toString();
            Path folder = Files.createTempDirectory(Path.of(args[0]), "packs");
            Path copy = folder.resolve(name);
            Files.copy(pack, copy);
            log.info("==== {}", name);
            Executor here = Runnable::run;
            try {
                var repository = ServerPacksSource.createPackRepository(folder, new DirectoryValidator(p -> true));
                var enabled = new WorldDataConfiguration(new DataPackConfig(List.of("vanilla", "file/" + name), List.of()), FeatureFlags.DEFAULT_FLAGS);
                var config = new WorldLoader.InitConfig(new WorldLoader.PackConfig(repository, enabled, false, true), Commands.CommandSelection.DEDICATED, LevelBasedPermissionSet.GAMEMASTER);
                WorldLoader.<Object, Object>load(config, context -> {
                    log.info("No existing world data, creating new world");
                    var flat = context.datapackWorldRegistries().lookupOrThrow(Registries.WORLD_PRESET).getOrThrow(WorldPresets.FLAT).value().createWorldDimensions();
                    var all = flat.bake(context.datapackDimensions().lookupOrThrow(Registries.LEVEL_STEM));
                    return new WorldLoader.DataLoadOutput<>(new Object(), all.dimensionsRegistryAccess());
                }, (resources, managers, layers, nothing) -> {
                    resources.close();
                    return managers;
                }, here, here).get();
                log.info("==== taken");
            } catch (Throwable e) {
                log.warn("Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode", e);
                log.info("==== refused");
            }
            Files.delete(copy);
            Files.delete(folder);
        }
        System.exit(0);
    }
}
