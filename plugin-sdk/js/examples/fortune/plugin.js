// Fortune cookies. Baked of wheat, cocoa and paper; whoever eats one reads their fortune a moment
// later. Players can write fortunes of their own, and the plugin remembers who ate how many.
//
//   /fortune          four cookies (operators)
//   /fortune write    a form to write a fortune in
//   /fortune eaters   who ate the most
//   /fortune wheat    how many cookies the ripe wheat around is good for
//
// The server's owner says whether players may write fortunes, and how long the paper takes to read
// (`/plugins settings fortune`).
import { ask, db, job, plugin, server, settings, sleep, storage } from 'flint-plugin'
import cookie from './cookie.png'
import fortunes from './fortunes.txt'

const known = fortunes.trim().split(/\r?\n/)
const written = () => storage.get('written', /** @type {string[]} */ ([]))

/** @param {string[]} from */
const pick = from => from[Math.floor(Math.random() * from.length)]

/** @param {import('flint-plugin').Player} player */
async function write(player) {
  const answer = await ask(player, {
    input: {
      title: 'A new fortune',
      fields: [
        { text: { label: 'What does it say?', placeholder: 'You will...', maxLength: 100 } },
        { toggle: { label: 'Sign it with my name' } },
      ],
    },
  })
  const [fortune, signed] = answer ?? []
  if (!fortune) return server.sendMessage(player, '§7The paper stays empty.')
  storage.set('written', [...written(), signed ? `${fortune} (${player.name})` : fortune])
  server.sendMessage(player, '§6Somebody will find it in a cookie.')
}

/**
 * The ripe wheat in the chunks around one. That is a million blocks to look at, which takes a
 * while: a job for another core, so that the game goes on meanwhile.
 * @param {import('flint-plugin').ChunkPos} middle
 */
function ripeWheat({ dimension, x, z }) {
  let ripe = 0
  for (let i = 0; i < 25; i++) {
    const chunk = server.readChunk({ dimension, x: x - 2 + (i % 5), z: z - 2 + Math.floor(i / 5) })
    const wheat = chunk?.palette.indexOf('minecraft:wheat[age=7]') ?? -1
    if (chunk && wheat >= 0) for (const block of chunk.blocks) if (block === wheat) ripe++
  }
  return ripe
}

export default plugin({
  name: 'Fortune Cookies',
  content: {
    items: [
      {
        name: 'cookie',
        displayName: 'Fortune Cookie',
        texture: cookie,
        maxStack: 16,
        behaviour: { food: { nutrition: 2, saturation: 0.4, eatTicks: 16, alwaysEdible: true } },
        traits: { description: ['There is a paper inside'], rarity: 'uncommon', composts: 0.85 },
      },
    ],
    recipes: [
      {
        name: 'cookie',
        input: { shapeless: ['minecraft:wheat', 'minecraft:cocoa_beans', 'minecraft:paper'] },
        output: 'fortune:cookie',
        count: 4,
      },
    ],
  },
  jobs: { ripeWheat },
  settings: {
    writing: { toggle: true, about: 'Whether players may write fortunes of their own.' },
    suspense: { time: '1s', about: 'How long it takes until one can read what is on the paper.' },
  },
  commands: {
    fortune: {
      description: 'Fortune cookies',
      usage: '/fortune [write|eaters|wheat]',
      complete: ({ args }) => (args.length === 1 ? ['write', 'eaters', 'wheat'] : []),
      run({ player, args: [what], reply }) {
        if (what === 'eaters') {
          const eaters = db.all('SELECT name, cookies FROM eaters ORDER BY cookies DESC, name LIMIT 5')
          return reply(eaters.map(({ name, cookies }) => `§6${name}§r ate ${cookies}`).join('\n') || 'Nobody ate one yet.')
        }
        if (!player) return reply('Only players can hold a cookie.')
        if (what === 'write') return settings.writing ? write(player) : reply('§cNobody writes fortunes here.')
        if (what === 'wheat') {
          const { dimension, x, z } = player.location
          const middle = { dimension, x: Math.floor(x / 16), z: Math.floor(z / 16) }
          return job('ripeWheat', middle).then(ripe => reply(`§6The ripe wheat around is good for ${ripe * 4} cookies.`))
        }
        if (what !== undefined) return false
        if (player.opLevel < 2) return reply('§cBake them: wheat, cocoa beans and paper.')
        server.giveItem(player, { id: 'fortune:cookie', count: 4 })
      },
    },
  },
  enable() {
    db.batch('CREATE TABLE IF NOT EXISTS eaters (uuid TEXT PRIMARY KEY, name TEXT, cookies INTEGER)')
    console.log(`${known.length + written().length} fortunes are ready`)
  },
  async onConsume(player, item) {
    if (item.id !== 'fortune:cookie') return
    db.run(
      'INSERT INTO eaters VALUES (?, ?, 1) ON CONFLICT (uuid) DO UPDATE SET name = excluded.name, cookies = cookies + 1',
      player.uuid,
      player.name,
    )
    server.sendActionBar(player, '§7There is a paper in it...')
    await sleep(settings.suspense)
    server.sendMessage(player, `§o"${pick([...known, ...written()])}"`)
  },
})
