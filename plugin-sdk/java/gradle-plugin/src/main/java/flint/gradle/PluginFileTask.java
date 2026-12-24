package flint.gradle;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.stream.Collectors;
import org.gradle.api.DefaultTask;
import org.gradle.api.file.RegularFileProperty;
import org.gradle.api.tasks.CacheableTask;
import org.gradle.api.tasks.InputFile;
import org.gradle.api.tasks.OutputFile;
import org.gradle.api.tasks.PathSensitive;
import org.gradle.api.tasks.PathSensitivity;
import org.gradle.api.tasks.TaskAction;

/** Adds the API that a plugin was built for to what TeaVM made. (Flint puts the two together as it loads the plugin.) */
@CacheableTask
public abstract class PluginFileTask extends DefaultTask {
    @InputFile
    @PathSensitive(PathSensitivity.NONE)
    public abstract RegularFileProperty getCompiled();

    @OutputFile
    public abstract RegularFileProperty getPluginFile();

    @TaskAction
    public void write() throws IOException {
        String api;
        try (var in = PluginFileTask.class.getResourceAsStream("/flint.wit")) {
            api = new String(in.readAllBytes(), StandardCharsets.UTF_8);
        }
        // (Without what it says to people.)
        api = api.lines().filter(line -> !line.isBlank() && !line.stripLeading().startsWith("//")).collect(Collectors.joining("\n"));
        var name = "flint-wit".getBytes(StandardCharsets.UTF_8);
        var section = new ByteArrayOutputStream();
        length(section, name.length);
        section.write(name);
        section.write(api.getBytes(StandardCharsets.UTF_8));
        var out = new ByteArrayOutputStream();
        out.write(Files.readAllBytes(getCompiled().get().getAsFile().toPath()));
        // (A section of WebAssembly that means nothing to WebAssembly itself.)
        out.write(0);
        length(out, section.size());
        section.writeTo(out);
        Files.write(getPluginFile().get().getAsFile().toPath(), out.toByteArray());
    }

    private static void length(ByteArrayOutputStream out, int n) {
        for (; n >= 0x80; n >>>= 7) out.write(n & 0x7F | 0x80);
        out.write(n);
    }
}
