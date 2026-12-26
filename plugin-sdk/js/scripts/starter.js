// A plugin for Flint: a welcome message and a `/hello` command, the same for Java and Bedrock players.
//
// This file in the server's `plugins` folder is all there is to it: `/plugins reload changed` starts it, or
// starts it anew, and `flint --test-plugin my-plugin.js` plays the tests in `my-plugin/tests` without a game.
//
// All that a script can do: https://github.com/SiderealEmu/FLINT-MC/blob/main/plugin-sdk/js/README.md#scripts

export default plugin({
  description: 'What it does',
  commands: {
    hello: {
      description: 'Says hello',
      run({ player, reply }) {
        reply(`§aHello, ${player?.name ?? 'console'}!`)
      },
    },
  },
  onJoin(player) {
    // (They were here all along when the server has only been updated.)
    if (server.carriedOver(player)) return
    server.sendMessage(player, `§eWelcome, ${player.name}`)
  },
})
