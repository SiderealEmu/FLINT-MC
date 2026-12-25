package flint.gradle;

import org.gradle.api.provider.ListProperty;
import org.gradle.api.provider.Property;

/** {@code flint { ... }} in a plugin's {@code build.gradle.kts}. */
public interface FlintExtension {
    /** The class that extends {@code flint.Plugin}. */
    Property<String> getMain();

    /** The plugin's id: its commands are also {@code /<id>:<command>}, its items {@code <id>:<item>}. The project's name if this is not said. */
    Property<String> getId();

    /** The name people see. The id if this is not said. */
    Property<String> getName();

    ListProperty<String> getAuthors();

    /** How heavy the plugin is on a server, from 1 to 10, for owners to go by. */
    Property<Integer> getImpact();
}
