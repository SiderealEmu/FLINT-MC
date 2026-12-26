import { plugin, server } from 'flint-plugin'

export default plugin({
  commands: {
    hello: {
      description: 'Says hello',
      run({ player, reply }) {
        reply(`§aHello, ${player?.name ?? 'console'}!`)
      },
    },
  },
  enable() {
    console.log('Hello from JavaScript')
  },
  onJoin(player) {
    // (They were here all along when the server has only been updated.)
    if (server.carriedOver(player)) return
    server.sendMessage(player, `§eWelcome, ${player.name}`)
  },
})
