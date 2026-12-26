// A script: put this file and the folder beside it into the server's plugins folder, and that is all.
// It greets who comes, counts how often they were here, and has a present for who comes often.
import ticket from './visits/ticket.png'
import { ordinal } from './visits/words.js'

const visitsOf = uuid => storage.get(uuid, { name: '', visits: 0 })

export default plugin({
  description: 'Greets players and counts their visits',
  settings: {
    present: { whole: 3, least: 1, about: 'The visit at which there is a golden ticket.' },
  },
  content: {
    items: [{ name: 'ticket', displayName: 'Golden ticket', texture: ticket, traits: { rarity: 'epic' } }],
  },
  commands: {
    visits: {
      description: 'Who came most often',
      aliases: ['regulars'],
      run({ reply }) {
        const all = storage.keys().map(visitsOf).sort((a, b) => b.visits - a.visits)
        reply(['§6Most visits:', ...all.slice(0, 5).map(({ name, visits }, i) => `§e${i + 1}. §f${name}: ${visits}`)].join('\n'))
      },
    },
  },
  async onJoin(player) {
    // (They were here all along when the server has only been updated.)
    if (server.carriedOver(player)) return
    const now = visitsOf(player.uuid).visits + 1
    storage.set(player.uuid, { name: player.name, visits: now })
    server.sendMessage(player, now === 1 ? `§eWelcome, ${player.name}!` : `§eWelcome back, ${player.name}: your ${ordinal(now)} visit.`)
    if (now !== settings.present) return
    await sleep(20)
    if (await ask(player, { confirm: { title: 'A present', body: 'You come often. Do you want a golden ticket?', yes: 'Yes!', no: 'No' } })) {
      server.giveItem(player, 'visits:ticket')
    }
  },
})
