package hello;

import flint.*;

/** Greets who joins, and has a command. Both work the same for Java and Bedrock players. */
public class HelloPlugin extends Plugin {
    @Override
    public void onEnable() {
        new Command("hello")
            .description("Say hello")
            .usage("/hello [name]")
            .run(call -> call.reply("§eHello, " + call.arg(0, call.sender().name()) + "!"));
        Log.info("ready");
    }

    @Override
    public void onJoin(Player player) {
        // (They were here all along when the server has only been updated.)
        if (player.carriedOver()) return;
        String edition = player.edition() == Edition.JAVA ? "Java" : "Bedrock";
        player.sendMessage("§aWelcome, " + player.name() + "! §7You joined from " + edition + " Edition.");
    }
}
