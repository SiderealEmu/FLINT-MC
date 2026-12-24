package flint;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** A command that somebody runs. */
public final class CommandCall {
    private final CommandSender sender;
    private final String command;
    private final List<String> args;
    private final Map<String, CommandValue> given = new HashMap<>();
    private boolean now = true;

    CommandCall(CommandSender sender, String command, List<String> args, boolean forms) {
        this.sender = sender;
        this.command = command;
        this.args = args;
        if (forms) Server.commandValues().forEach(part -> given.put(part.name(), part.value()));
    }

    void over() {
        now = false;
    }

    public CommandSender sender() {
        return sender;
    }

    /** The player who runs it, or null if it is the console, a command block or the like. */
    public Player player() {
        return sender.player();
    }

    /** The command's name. */
    public String command() {
        return command;
    }

    /** The words after the command's name. */
    public List<String> args() {
        return args;
    }

    /** One of the words after the command's name, from 0, or something else if there are fewer. */
    public String arg(int i, String otherwise) {
        return i < args.size() ? args.get(i) : otherwise;
    }

    /** Answers whoever ran it, also later. */
    public void reply(String message) {
        if (now) Server.reply(message);
        else if (player() != null) Server.sendMessage(player(), message);
        else Log.info(message);
    }

    /** Tells them in red why it cannot be done. It has failed, for command blocks too. */
    public void refuse(String why) {
        if (now) Server.refuse(why);
        else reply("§c" + why);
    }

    // ----- what the parts of its form were given -----

    /** Whether a part was typed. */
    public boolean has(String part) {
        return given.containsKey(part);
    }

    private <T> T part(String part, T value) {
        if (value == null) throw new IllegalArgumentException("/" + command + (has(part) ? " has something else for " : " was typed without ") + part);
        return value;
    }

    private CommandValue value(String part) {
        return part(part, given.get(part));
    }

    /** What was typed for a {@link Part#text}, {@link Part#choice}, {@link Part#name}, {@link Part#rest} or {@link Part#block}. */
    public String text(String part) {
        CommandValue value = value(part);
        return part(part, value.text() != null ? value.text() : value.block());
    }

    /** What was typed for a {@link Part#whole}, or the ticks of a {@link Part#time}. */
    public int whole(String part) {
        return part(part, value(part).whole());
    }

    public double number(String part) {
        return part(part, value(part).number());
    }

    public boolean yesNo(String part) {
        return part(part, value(part).yesNo());
    }

    public Player player(String part) {
        return part(part, value(part).player());
    }

    public List<Player> players(String part) {
        return part(part, value(part).players());
    }

    public Entity entity(String part) {
        return part(part, value(part).entity());
    }

    public List<Entity> entities(String part) {
        return part(part, value(part).entities());
    }

    public Location position(String part) {
        return part(part, value(part).position());
    }

    public BlockPos blockPosition(String part) {
        return part(part, value(part).blockPosition());
    }

    public ItemStack item(String part) {
        return part(part, value(part).item());
    }

    public Dimension dimension(String part) {
        return part(part, value(part).dimension());
    }
}
