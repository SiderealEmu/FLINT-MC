package flint;

import java.util.List;

/**
 * The parts commands are made of ({@link Command#form}). Each has a name, by which {@link CommandCall} knows it and which
 * players see: {@code /gems give <to> <count>}.
 *
 * <p>Selectors such as {@code @a} are for operators of level 2 and up, as in the game's own commands.
 */
public final class Part {
    private Part() {}

    private static CommandPart made(String name, CommandTakes takes) {
        return new CommandPart(name).withTakes(takes);
    }

    /** This word itself. */
    public static CommandPart word(String word) {
        return made(word, CommandTakes.WORD);
    }

    /** One of these words. */
    public static CommandPart choice(String name, String... words) {
        return made(name, CommandTakes.choice(List.of(words)));
    }

    /** {@code true} or {@code false}. */
    public static CommandPart yesNo(String name) {
        return made(name, CommandTakes.YES_NO);
    }

    /** A whole number. */
    public static CommandPart whole(String name, int least, int most) {
        return made(name, CommandTakes.whole(new Pair<>(least, most)));
    }

    /** A number. */
    public static CommandPart number(String name, double least, double most) {
        return made(name, CommandTakes.number(new Pair<>(least, most)));
    }

    /** A length of time: {@code 90s}, {@code 2d} or a number of ticks. {@link CommandCall#whole} has the ticks. */
    public static CommandPart time(String name) {
        return made(name, CommandTakes.TIME);
    }

    /** One player who is here. */
    public static CommandPart player(String name) {
        return made(name, CommandTakes.PLAYER);
    }

    /** Players who are here: one by name, or those a selector finds. */
    public static CommandPart players(String name) {
        return made(name, CommandTakes.PLAYERS);
    }

    /** One entity. */
    public static CommandPart entity(String name) {
        return made(name, CommandTakes.ENTITY);
    }

    public static CommandPart entities(String name) {
        return made(name, CommandTakes.ENTITIES);
    }

    /** A place: {@code 10 64 -3}, {@code ~ ~1 ~} or {@code ^ ^ ^5}. */
    public static CommandPart position(String name) {
        return made(name, CommandTakes.POSITION);
    }

    /** The place of a block. */
    public static CommandPart blockPosition(String name) {
        return made(name, CommandTakes.BLOCK_POSITION);
    }

    /** An item: {@code diamond_sword}, or one of a plugin's. */
    public static CommandPart item(String name) {
        return made(name, CommandTakes.ITEM);
    }

    /** A block, with its properties if they are typed: {@code oak_stairs[facing=east]}. */
    public static CommandPart block(String name) {
        return made(name, CommandTakes.BLOCK);
    }

    public static CommandPart dimension(String name) {
        return made(name, CommandTakes.DIMENSION);
    }

    /** A word out of a list that {@link Server#setCommandNames} says and can change. */
    public static CommandPart name(String name, String list) {
        return made(name, CommandTakes.name(list));
    }

    /** One word, or several in quotes. */
    public static CommandPart text(String name) {
        return made(name, CommandTakes.TEXT);
    }

    /** All the rest of the line. Only the last part can be this. */
    public static CommandPart rest(String name) {
        return made(name, CommandTakes.REST);
    }
}
