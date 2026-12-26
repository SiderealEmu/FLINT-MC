// A script: the dragon of the End comes back some time after it was beaten, so that everybody gets to fight it.
// Put this file into the server's plugins folder, and that is all.
const end = 'the-end'

const back = () => {
  try {
    server.respawnDragon(end)
    server.broadcast('§5The dragon is on its way back to the End.')
    storage.delete('since')
  } catch {
    // Nobody is there: it comes when somebody is.
  }
}

export default plugin({
  description: 'Brings the dragon of the End back some time after it was beaten',
  settings: {
    minutes: { whole: 60, least: 1, about: 'How long the End is without a dragon, in minutes.' },
  },
  commands: {
    dragon: {
      description: 'How the fight for the End stands',
      run({ reply }) {
        const fight = server.dragonFight(end)
        const since = storage.get('since')
        if (!fight) reply('§7Nobody has been in the End yet.')
        else if (fight.returning) reply('§5It is on its way back.')
        else if (!fight.beaten) reply(`§dIt lives, and ${fight.crystals} crystals heal it.`)
        else if (since === undefined) reply('§7It is dead.')
        else reply(`§7It is dead, and comes back in ${Math.max(0, Math.ceil(settings.minutes - (Date.now() - since) / 60000))} minutes.`)
      },
    },
  },
  enable() {
    // (Written down as a time of day, so that a restart does not begin anew.)
    every(100, () => {
      const fight = server.dragonFight(end)
      if (!fight?.beaten || fight.returning) return
      const since = storage.get('since')
      if (since === undefined) storage.set('since', Date.now())
      else if (Date.now() - since >= settings.minutes * 60000) back()
    })
  },
})
