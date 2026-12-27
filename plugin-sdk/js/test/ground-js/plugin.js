// For Flint's own tests: land of the plugin's own, areas of blocks and buildings, and whether they add up.
import { Area, Dice, Noise, buildingParts, job, openMenu, plugin, server, sleep } from 'flint-plugin'

/** @type {(got: unknown, want: unknown) => void} */
const same = (got, want) => {
  const [a, b] = [got, want].map(v => JSON.stringify(v))
  if (a !== b) throw new Error(`${a} is not ${b}`)
}

export default plugin({
  jobs: {
    sum(input) {
      if (!Number.isInteger(input)) throw new TypeError(`no number: ${input}`)
      let sum = 0
      for (let i = input; i > 0; i--) sum += i
      return `sum ${sum}`
    },
  },
  land: {
    gentle(chunk) {
      const hills = new Noise(chunk.seed, 4)
      for (const [x, z] of chunk.columns()) chunk.fill(x, z, -Infinity, 70 + Math.floor(hills.at(x / 50, z / 50) * 20), 'stone')
      chunk.dress()
      // A floor over four chunks, of which each makes its own part.
      chunk.fillBox([-20, 100, -20], [20, 100, 20], 'oak_planks')
      chunk.set(3, 101, -2, 'chest[facing=east]')
      chunk.contents(3, 101, -2, '{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}')
    },
  },
  commands: {
    sums: {
      async run({ reply }) {
        const dice = new Dice(-1, 3, -4, 9)
        same([dice.throw(), dice.throw(), dice.throw()].map(n => n >>> 0), [3_256_867_271, 1_349_137_909, 1_475_694_183])
        same(new Noise((1n << 40n) | 99n, 3).at3(1.25, -7.5, 1000.125).toFixed(12), '-0.156054760729')
        await parts()
        reply('sums: right')
      },
    },
    job: {
      async run({ reply }) {
        reply(`job: ${await job('sum', 1000)}`)
        await job('sum', 'many').catch(error => reply(`job: ${error.message.split('\n')[0]}`))
      },
    },
    look: {
      async run({ player, reply }) {
        if (!player) return reply('Only a player can do that')
        /** @type {(...slots: number[]) => { slot: number, item: { id: string } }[]} */
        const stone = (...slots) => slots.map(slot => ({ slot, item: { id: 'minecraft:stone' } }))
        const first = openMenu(player, { title: 'First', rows: 1, items: stone(0, 1, 2), open: [{ slot: 8 }], keeping: 'hand-over' })
        let click
        while ((click = await first.click()) && click.slot !== 2) {
          reply(`first: ${click.slot}`)
          // (What is clicked meanwhile waits.)
          if (click.slot === 0) await sleep(20)
          else first.close()
        }
        if (!click) return reply(`the first is gone, with ${first.items[0]?.item.count} emeralds`)
        // Another takes its place, which ends the first.
        const second = openMenu(player, { title: 'Second', rows: 1, items: { 0: 'stone', 1: { id: 'bread', onClick: () => reply('bread!') } } })
        const end = await first.click()
        first.close()
        reply(`the first is gone: ${!end}, the second is not`)
        for await (const { slot, click } of second) reply(`second: ${slot} ${click}`)
        server.broadcast('the second is gone')
      },
    },
    land: {
      async run({ reply }) {
        const world = server.createWorld({ name: 'hills', ground: { own: { land: 'gentle', biomes: ['meadow'] } } })
        /** @type {(x: number, y: number, z: number) => import('flint-plugin').BlockPosLike} */
        const at = (x, y, z) => ({ dimension: world, x, y, z })
        server.holdChunks(Array.from({ length: 36 }, (_, i) => ({ dimension: world, x: (i % 6) - 3, z: Math.floor(i / 6) - 3 })))
        let floor
        for (let left = 200; !floor; left--) {
          try {
            floor = Area.read(at(-20, 100, -20), at(20, 101, 20))
          } catch (error) {
            if (!left) throw error
            await sleep(1)
          }
        }
        same(floor.dataAt(23, 1, 18)?.includes('bread'), true)
        reply(`made: ${floor.count()[0]} ${floor.get(23, 1, 18)}`)

        floor.replace('oak_planks', 'glass')
        const changed = floor.place(at(-20, 110, -20), { turn: 'right' })
        reply(`placed: ${changed}, ${server.getBlock(at(20 - 18, 111, -20 + 23))}`)

        const house = server.readBuilding(server.writeBuilding({ area: floor }, 'schematic'))
        const all = buildingParts(at(-20, 120, -20), house)
        const sum = all.reduce((sum, part) => sum + server.placeBuilding(part.at, part.what, {}), 0)
        reply(`built: ${sum} in ${all.length} parts, ${server.getBlock(at(3, 121, -2))}`)
        server.removeWorld(world)
      },
    },
  },
})

const turns = /** @type {const} */ (['none', 'right', 'around', 'left'])
const mirrors = /** @type {const} */ (['none', 'left-right', 'front-back'])

/** Pieces lie where the whole would, however it is turned. */
async function parts() {
  const area = new Area(40, 2, 35)
  area.fillWith((x, y, z) => area.kind(`b${(x + (z + y * 35) * 40) % 97}`))
  area.setData(39, 1, 34, '{a:1}')
  const whole = { area, entities: [{ x: 33.5, y: 1, z: 34.9, data: '{id:"cow"}' }] }
  /** @type {import('flint-plugin').BlockPosLike} */
  const at = { dimension: 'overworld', x: -5, y: 31, z: 100 }
  for (const turn of turns) {
    await sleep(1)
    for (const mirror of mirrors) {
      const parts = buildingParts(at, whole, { turn, mirror })
      const [got, want] = [put(parts, turn, mirror), put([{ at, what: whole }], turn, mirror)]
      same(got.size, want.size)
      for (const [place, block] of want) if (got.get(place) !== block) throw new Error(`${turn} ${mirror} ${place}: ${got.get(place)}, not ${block}`)
      same(parts.at(-1)?.what.entities.length, 1)
      same(parts.map(part => part.what.area.data.length).reduce((a, b) => a + b), 1)
    }
  }
}

/**
 * Where every block goes: mirrored first, then turned, the way of the game.
 *
 * @param {{ at: import('flint-plugin').BlockPosLike, what: { area: Area } }[]} list
 * @param {typeof turns[number]} turn
 * @param {typeof mirrors[number]} mirror
 */
function put(list, turn, mirror) {
  const world = new Map()
  for (const { at, what } of list) {
    const { width: w, depth: d, blocks, palette } = what.area
    for (let i = 0; i < blocks.length; i++) {
      if (!palette[blocks[i]]) continue
      let [x, y, z] = [i % w, Math.floor(i / (w * d)), Math.floor(i / w) % d]
      if (mirror === 'front-back') x = w - 1 - x
      if (mirror === 'left-right') z = d - 1 - z
      const [tx, tz] = { none: [x, z], right: [d - 1 - z, x], around: [w - 1 - x, d - 1 - z], left: [z, w - 1 - x] }[turn]
      const place = `${at.x + tx} ${at.y + y} ${at.z + tz}`
      if (world.has(place)) throw new Error(`${place} twice`)
      world.set(place, palette[blocks[i]])
    }
  }
  return world
}
