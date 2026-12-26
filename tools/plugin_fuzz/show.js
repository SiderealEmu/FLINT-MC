// Everything that the plugins of a server bring, one after the other before the eyes of one player: their
// blocks, their items in the hand and on the ground, their mobs, and what their commands do. `show.py` puts
// this script into the plugins' folder and says `show Listener` on the console.
const EACH = { blocks: 24, items: 12, mobs: 4, commands: 8 } // of them a tick
// Words that many commands know. (Not every command is one to try: `leaves` out what ends things.)
const WORDS = ['', ' help', ' list', ' menu', ' on']

const theirs = kind => server.registry(kind).filter(id => !/^(minecraft|flint):/.test(id))

function* chunks(all, size) {
  for (let i = 0; i < all.length; i += size) yield all.slice(i, i + size)
}

async function run(lines, each) {
  for (const some of chunks(lines, each)) {
    for (const line of some) server.runCommand(line)
    await sleep(1)
  }
}

const at = i => `~${(i % 24) - 12} ~${1 + Math.floor(i / 576)} ~${(Math.floor(i / 24) % 24) - 12}`

export default plugin({
  description: 'Shows what all plugins bring',
  commands: {
    show: {
      opLevel: 4,
      async run({ args: [name, ...leaves], reply }) {
        const as = `execute as ${name} at @s run `
        const [blocks, items, mobs] = [theirs('block'), theirs('item'), theirs('entity_type')]
        const commands = server.commands().filter(c => c.plugin && c.plugin !== 'show' && ![c.name, ...c.aliases].some(n => leaves.includes(n)))
        for (const line of ['time set noon', `gamemode creative ${name}`, 'gamerule mob_griefing false', 'gamerule send_command_feedback false']) server.runCommand(line)
        await run(blocks.map((id, i) => `${as}setblock ${at(i)} ${id}`), EACH.blocks)
        await sleep(20)
        await run(blocks.map((_, i) => `${as}setblock ${at(i)} air destroy`), EACH.blocks)
        await run(items.flatMap(id => [`item replace entity ${name} weapon.mainhand with ${id}`, `${as}summon item ~2 ~1 ~ {Item:{id:"${id}",count:1}}`]), EACH.items * 2)
        await run(mobs.map((id, i) => `${as}summon ${id} ~${(i % 9) - 4} ~1 ~${Math.floor(i / 9) - 4}`), EACH.mobs)
        await sleep(40)
        await run(commands.flatMap(c => [c.name, ...c.aliases].flatMap(n => WORDS.map(w => as + n + w))), EACH.commands)
        await sleep(40)
        server.log('info', `shown: ${blocks.length} blocks, ${items.length} items, ${mobs.length} mobs, ${commands.length} commands`)
      },
    },
  },
})
