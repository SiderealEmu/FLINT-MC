package homes

import flint.*

/** `/home`, `/home set` and `/home list`: places to go back to. Standing still for a moment takes one there. */
class HomesPlugin : Plugin() {
    /** Who is about to go home, by their numbers. */
    private val leaving = HashMap<Int, Timers>()

    override fun info(): PluginInfo = super.info().withSettings(
        Settings.time("wait", "3s", "How long to stand still before going home."),
        Settings.whole("most", 10, 1, 100, "How many homes a player may have."),
    )

    override fun onEnable() {
        Db.batch("CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, dimension TEXT, x REAL, y REAL, z REAL, yaw REAL, PRIMARY KEY (owner, name))")
        Command("home")
            .description("Places to go back to")
            .form()
            .form(Part.text("name"))
            .form(Part.word("set"))
            .form(Part.word("set"), Part.text("name"))
            .form(Part.word("list"))
            .run(::home)
    }

    private fun home(call: CommandCall) {
        val player = call.player() ?: return call.refuse("Only players have a home.")
        val name = if (call.has("name")) call.text("name") else "home"
        when {
            call.has("set") -> {
                val at = player.location()
                val others = Db.query("SELECT COUNT(*) FROM homes WHERE owner = ? AND name <> ?", player.uuid(), name).rows()[0][0].integer()
                if (others >= Settings.whole("most")) return call.refuse("You have $others homes, and no more fit.")
                Db.execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?, ?, ?, ?)", player.uuid(), name, at.dimension().id(), at.x(), at.y(), at.z(), at.yaw())
                call.reply("§a$name is here now.")
            }
            call.has("list") -> list(player)
            else -> go(player, name)
        }
    }

    private fun list(player: Player) {
        val names = Db.query("SELECT name FROM homes WHERE owner = ? ORDER BY name", player.uuid()).rows().map { it[0].text() }
        if (names.isEmpty()) player.sendMessage("§7You have no home yet: /home set")
        else Forms.ask(player, ButtonForm("Where to?").withButtons(names)) { button -> go(player, names[button]) }
    }

    private fun go(player: Player, name: String) {
        val homes = Db.query("SELECT dimension, x, y, z, yaw FROM homes WHERE owner = ? AND name = ?", player.uuid(), name)
        val home = homes.rows().firstOrNull()
        val dimension = home?.let { Dimension.named(it[0].text()) }
        if (home == null || dimension == null) {
            player.sendMessage(if (home == null) "§cYou have no home called $name." else "§cThat world is gone.")
            return
        }
        val to = Location(dimension, home[1].real(), home[2].real(), home[3].real()).withYaw(home[4].real().toFloat())
        leaving.remove(player.id())?.cancel()
        val wait = Settings.time("wait")
        player.sendMessage("§eStand still for ${wait / 20} seconds.")
        leaving[player.id()] = Timers.after(wait) {
            leaving.remove(player.id())
            player.teleport(to)
            player.sendMessage("§aWelcome back.")
        }
    }

    override fun onMove(player: Player, from: Location, to: Location): Outcome {
        if (from.block() != to.block()) leaving.remove(player.id())?.let {
            it.cancel()
            player.sendMessage("§cYou moved.")
        }
        return Outcome.ALLOW
    }

    override fun onQuit(player: Player) {
        leaving.remove(player.id())?.cancel()
    }
}
