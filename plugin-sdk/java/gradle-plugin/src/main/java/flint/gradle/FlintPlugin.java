package flint.gradle;

import java.util.Map;
import java.util.TreeSet;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.Task;
import org.gradle.api.plugins.BasePlugin;
import org.gradle.api.plugins.JavaPlugin;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.SourceSet;
import org.gradle.api.tasks.SourceSetContainer;
import org.gradle.api.tasks.compile.JavaCompile;
import org.teavm.gradle.TeaVMPlugin;
import org.teavm.gradle.api.TeaVMExtension;
import org.teavm.gradle.tasks.GenerateWasmGCTask;

/** Makes {@code gradle build} write {@code build/<id>.wasm}, which goes into the server's {@code plugins} folder. */
public class FlintPlugin implements Plugin<Project> {
    /** The version of Java that a plugin's classes are for. */
    private static final int JAVA = 21;

    @Override
    public void apply(Project project) {
        project.getPluginManager().apply(JavaPlugin.class);
        project.getPluginManager().apply(TeaVMPlugin.class);
        var flint = project.getExtensions().create("flint", FlintExtension.class);
        flint.getId().convention(project.getName());
        flint.getName().convention(flint.getId());

        // (TeaVM reads the classes of no Java that is newer than itself, whichever one builds the plugin.)
        project.getTasks().withType(JavaCompile.class).configureEach(task -> {
            task.getOptions().getRelease().convention(JAVA);
            task.getOptions().setEncoding("UTF-8");
        });
        project.getPluginManager().withPlugin("org.jetbrains.kotlin.jvm", kotlin -> project.getTasks().configureEach(FlintPlugin::kotlin));

        project.getDependencies().add(JavaPlugin.IMPLEMENTATION_CONFIGURATION_NAME, "flint:sdk:1");
        project.getDependencies().add(TeaVMPlugin.CONFIGURATION_NAME, "flint:tools:1");
        // (That part of TeaVM talks to a browser as soon as it is there.)
        project.getConfigurations().getByName(TeaVMPlugin.CONFIGURATION_NAME).exclude(Map.of("group", "org.teavm", "module", "teavm-jso-impl"));

        // (This one is for extensions of TeaVM, and has javac warn about its age.)
        project.getConfigurations().getByName(JavaPlugin.ANNOTATION_PROCESSOR_CONFIGURATION_NAME).exclude(Map.of("group", "org.teavm"));

        var resources = project.getExtensions().getByType(SourceSetContainer.class).getByName(SourceSet.MAIN_SOURCE_SET_NAME).getResources();
        var wasm = project.getExtensions().getByType(TeaVMExtension.class).getWasmGC();
        wasm.getMainClass().set("flint.Inner");
        wasm.getTargetFileName().set("plugin.wasm");
        wasm.getAddedToWebApp().set(false);
        wasm.getObfuscated().set(false);
        wasm.getModularRuntime().set(false);
        wasm.getCopyRuntime().set(false);
        wasm.getSourceMap().set(false);
        wasm.getProperties().putAll(project.provider(() -> Map.of(
            "flint.main", flint.getMain().get(),
            "flint.id", flint.getId().get(),
            "flint.name", flint.getName().get(),
            "flint.version", String.valueOf(project.getVersion()),
            "flint.description", project.getDescription() == null ? "" : project.getDescription(),
            "flint.authors", String.join("\n", flint.getAuthors().get()))));
        wasm.getProperties().put("flint.resources", project.provider(() -> {
            var names = new TreeSet<String>();
            resources.getAsFileTree().visit(file -> {
                if (!file.isDirectory()) names.add(file.getPath());
            });
            return String.join("\n", names);
        }));

        var compiled = project.getTasks().named(TeaVMPlugin.WASM_GC_TASK_NAME, GenerateWasmGCTask.class);
        var plugin = project.getTasks().register("plugin", PluginFileTask.class, task -> {
            task.setGroup(BasePlugin.BUILD_GROUP);
            task.setDescription("Makes the plugin's file, which goes into the server's plugins folder.");
            task.dependsOn(compiled);
            task.getCompiled().fileProvider(compiled.map(c -> c.getOutputDir().get().toPath().resolve("plugin.wasm").toFile()));
            task.getImpact().set(flint.getImpact());
            task.getPluginFile().convention(project.getLayout().getBuildDirectory().file(flint.getId().map(id -> id + ".wasm")));
        });
        project.getTasks().named(BasePlugin.ASSEMBLE_TASK_NAME, task -> task.dependsOn(plugin));
    }

    /** The same for Kotlin's compiler. (By names, as its plugin is there only where a plugin is written in Kotlin.) */
    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void kotlin(Task task) {
        try {
            Object options = task.getClass().getMethod("getCompilerOptions").invoke(task);
            var target = (Property) options.getClass().getMethod("getJvmTarget").invoke(options);
            Class version = Class.forName("org.jetbrains.kotlin.gradle.dsl.JvmTarget", true, options.getClass().getClassLoader());
            target.set(Enum.valueOf(version, "JVM_" + JAVA));
        } catch (ReflectiveOperationException e) {
            // (No task of its compiler, or one that says it in another way: then it is what Kotlin takes by itself.)
        }
    }
}
