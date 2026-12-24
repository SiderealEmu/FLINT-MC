package hello

import flint.*

/** Greets who joins, and has a command. Both work the same for Java and Bedrock players. */
class HelloPlugin : Plugin() {
    override fun onEnable() {
        Command("hello")
            .description("Say hello")
            .usage("/hello [name]")
            .run { call -> call.reply("§eHello, ${call.arg(0, call.sender().name())}!") }
        Log.info("ready")
    }

    override fun onJoin(player: Player): Outcome {
        val edition = if (player.edition() == Edition.JAVA) "Java" else "Bedrock"
        player.sendMessage("§aWelcome, ${player.name()}! §7You joined from $edition Edition.")
        return Outcome.ALLOW
    }
}
