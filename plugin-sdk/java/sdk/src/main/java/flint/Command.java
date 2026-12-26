package flint;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.function.Function;

/**
 * A command of the plugin's:
 *
 * <pre>{@code
 * new Command("warp")
 *     .description("Places to go to")
 *     .form(Part.word("go"), Part.text("place"))
 *     .form(Part.word("go"), Part.text("place"), Part.players("who"))
 *     .run(call -> go(call.text("place"), call.has("who") ? call.players("who") : List.of(call.player())));
 * }</pre>
 *
 * <p>Both editions show the forms and complete them, and only what fits one of them reaches the plugin.
 * Without a form a command takes any words ({@link CommandCall#args}).
 */
public final class Command {
    private static final Map<String, Command> ALL = new HashMap<>();
    private static final Map<String, Command> ALIASES = new HashMap<>();
    private CommandSpec spec;
    private Consumer<CommandCall> run;
    private Function<CommandCall, List<String>> complete;

    public Command(String name) {
        spec = new CommandSpec(name);
    }

    /** One line about what it does. */
    public Command description(String description) {
        spec = spec.withDescription(description);
        return this;
    }

    /** How to use it, shown when it is used wrongly. (One with a form needs none.) */
    public Command usage(String usage) {
        spec = spec.withUsage(usage);
        return this;
    }

    /** Other names for it. */
    public Command aliases(String... aliases) {
        spec = spec.withAliases(aliases);
        return this;
    }

    /** The operator level needed; 0, for everyone, if this is not said. */
    public Command opLevel(int level) {
        spec = spec.withOpLevel(level);
        return this;
    }

    /** A permission that is needed instead of the level: the plugin's id, a dot, then a name. */
    public Command permission(String node) {
        spec = spec.withPermission(node);
        return this;
    }

    /** One way to write it. Without any parts it is the name alone. */
    public Command form(CommandPart... parts) {
        List<List<CommandPart>> forms = new ArrayList<>(spec.forms());
        forms.add(List.of(parts));
        spec = spec.withForms(forms);
        return this;
    }

    /** The words that could stand where the last of {@link CommandCall#args} is, for commands without a form. */
    public Command complete(Function<CommandCall, List<String>> complete) {
        this.complete = complete;
        return this;
    }

    /** What it does. This is what adds the command to the game. */
    public void run(Consumer<CommandCall> run) {
        this.run = run;
        Server.registerCommand(spec);
        ALL.put(spec.name().toLowerCase(), this);
        for (String alias : spec.aliases()) ALIASES.put(alias.toLowerCase(), this);
    }

    /** The command somebody typed: a command's own name comes before another's alias. */
    private static Command of(String name) {
        Command command = ALL.get(name);
        return command != null ? command : ALIASES.get(name);
    }

    static Outcome typed(CommandSender sender, String name, List<String> args) {
        Command command = of(name);
        if (command == null) return null;
        CommandCall call = new CommandCall(sender, name, args, !command.spec.forms().isEmpty());
        try {
            command.run.accept(call);
        } catch (ServerError refused) {
            // (Such as "no such item": whoever typed it is told.)
            call.refuse(refused.getMessage());
        } catch (Throwable t) {
            Inner.failed("/" + name, t);
            call.refuse("An error occurred trying to execute that command");
        } finally {
            call.over();
        }
        return Outcome.ALLOW;
    }

    static List<String> completed(CommandSender sender, String name, List<String> args) {
        Command command = of(name);
        if (command == null || command.complete == null) return null;
        String typed = args.isEmpty() ? "" : args.get(args.size() - 1).toLowerCase();
        List<String> out = new ArrayList<>();
        for (String word : command.complete.apply(new CommandCall(sender, name, args, false))) {
            if (word.toLowerCase().startsWith(typed)) out.add(word);
        }
        return out;
    }
}
