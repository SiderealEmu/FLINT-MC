package contest;

import flint.*;

/**
 * Digging contests: {@code /contest start 90s stone}, and whoever breaks the most stone in that time gets a medal.
 *
 * <p>Shows a command with several forms, a timer, a bar across the screen, an item of the plugin's own, a form, settings
 * for the server's owner and what stays when the server stops.
 */
public class ContestPlugin extends Plugin {
    /** The one that is going on, or null. */
    private Contest contest;

    @Override
    public PluginInfo info() {
        return super.info().withSettings(
            Settings.text("prize", "minecraft:diamond", "The item that the winner gets besides the medal, or nothing."),
            Settings.whole("count", 3, 1, 64, "How many of it."));
    }

    @Override
    public Content content() {
        CustomItem medal = new CustomItem("medal", "Medal", Resources.bytes("medal.png"))
            .withMaxStack(16)
            .withTraits(new ItemTraits().withRarity(Rarity.RARE));
        return new Content().withItems(medal);
    }

    @Override
    public void onEnable() {
        new Command("contest")
            .description("Digging contests")
            .form()
            .form(Part.word("start"), Part.time("time"))
            .form(Part.word("start"), Part.time("time"), Part.block("block"))
            .form(Part.word("stop"))
            .run(this::contest);
        Words.add("contest.wins", "how many contests they have won", (detail, about) -> about == null ? null : String.valueOf(wins(about)));
    }

    private void contest(CommandCall call) {
        boolean start = call.has("start");
        if ((start || call.has("stop")) && !call.sender().isOp(2)) {
            call.refuse("Only operators start and stop contests.");
        } else if (start && contest != null) {
            call.refuse("One contest at a time.");
        } else if (start) {
            contest = new Contest(call.has("block") ? call.text("block") : null, call.whole("time"), this::over);
            Server.broadcast("§6A contest! §eWho breaks the most " + contest.what() + "?");
        } else if (call.has("stop")) {
            if (contest == null) call.refuse("There is no contest.");
            else contest.end();
        } else if (call.player() != null) {
            standings(call.player());
        } else {
            call.reply(contest == null ? "There is no contest." : String.join("\n", contest.lines()));
        }
    }

    private void standings(Player player) {
        String text = contest == null ? "There is no contest now." : String.join("\n", contest.lines());
        ButtonForm form = new ButtonForm("Contest")
            .withBody(text + "\n\nYou have won " + wins(player) + ".")
            .withButtons("Good to know", "Who has won the most?");
        Forms.ask(player, form, button -> {
            if (button == 1) player.sendMessage("§6" + best());
        });
    }

    private void over(Player winner, int count) {
        contest = null;
        if (winner == null) {
            Server.broadcast("§6The contest is over, and nobody dug anything.");
            return;
        }
        Server.broadcast("§6The contest is over: §e" + winner.name() + " wins with " + count + "!");
        Storage.set("wins." + winner.uuid(), wins(winner) + 1);
        Storage.set("name." + winner.uuid(), winner.name());
        winner.giveItem(new ItemStack("contest:medal"));
        String prize = Settings.text("prize");
        if (!prize.isEmpty()) winner.giveItem(new ItemStack(prize, Settings.whole("count")));
        Server.playSound("minecraft:ui.toast.challenge_complete", winner.location(), 1, 1, winner);
    }

    private static int wins(Player player) {
        return Storage.get("wins." + player.uuid(), 0);
    }

    private static String best() {
        return Storage.keys("wins.").stream()
            .max((a, b) -> Integer.compare(Storage.get(a, 0), Storage.get(b, 0)))
            .map(key -> Storage.get("name." + key.substring("wins.".length()), "?") + " has won " + Storage.get(key, 0) + ".")
            .orElse("Nobody has won yet.");
    }

    @Override
    public Outcome onBlockBreak(Player player, BlockPos pos, String block) {
        if (contest != null) contest.dug(player, block);
        return Outcome.ALLOW;
    }

    @Override
    public void onDisable() {
        if (contest != null) contest.end();
    }
}
