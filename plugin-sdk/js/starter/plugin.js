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
    server.sendMessage(player, `§eWelcome, ${player.name}`)
  },
})
