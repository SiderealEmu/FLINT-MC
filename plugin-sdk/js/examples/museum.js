// A script: a museum of everything the plugins of this server bring. Put this file into the server's plugins folder;
// `/museum` lists the plugins, and leads into a hall with the blocks, items and mobs of one of them. Whoever looks at a
// piece reads its name and id, and in creative mode a click on one takes a copy along. `/museum leave` goes back home.
const HALL = 48 // From one hall to the next: each has a strip of the museum's world for itself.
const AISLES = [-7, -5, -3, 3, 5, 7] // Where blocks stand, to both sides of the way through the middle.
const KINDS = [['block', 'blocks'], ['item', 'items'], ['entity_type', 'mobs']]
const EACH = 40 // Pieces put up in a tick.

const pieces = new Map() // What stands where, by `x,y,z`.
const building = new Set()
const reading = new Map() // What a player looks at, by their id.
let world, floor

const key = ({ x, y, z }) => [x, y, z].map(Math.floor).join()
const inside = place => JSON.stringify(place.dimension) === JSON.stringify(world)
const halls = () => storage.get('halls', {})

// Everything a plugin brings, by kind: ids begin with its own. (A block's item is not shown twice.)
function collections() {
  const all = Object.fromEntries(server.plugins().map(({ id, name, version }) => [id, { id, name, version, blocks: [], items: [], mobs: [] }]))
  const blocks = new Set(server.registry('block'))
  for (const [kind, list] of KINDS) {
    for (const thing of server.registry(kind)) {
      if (list !== 'items' || !blocks.has(thing)) all[thing.split(':')[0]]?.[list].push(thing)
    }
  }
  return Object.values(all).filter(c => c.blocks.length + c.items.length + c.mobs.length)
}

const count = c => KINDS.filter(([, list]) => c[list].length).map(([, list]) => `${c[list].length} ${c[list].length === 1 ? list.slice(0, -1) : list}`).join(', ')

// Where each piece stands: blocks in rows, items in frames on two walls, mobs along the way.
function plan({ blocks, items, mobs }, hall) {
  const [middle, all] = [hall * HALL, []]
  let z = 4
  blocks.forEach((id, i) => all.push({ what: 'block', id, x: middle + AISLES[i % 6], y: floor + 2, z: z + 2 * Math.floor(i / 6) }))
  z += 2 * Math.ceil(blocks.length / 6) + 2
  items.forEach((id, i) => all.push({ what: 'item', id, x: middle + (i % 2 ? 4 : -4), y: floor + 1 + (Math.floor(i / 2) % 3), z: z + Math.floor(i / 6) }))
  z += Math.ceil(items.length / 6) + 4
  mobs.forEach((id, i) => all.push({ what: 'entity', id, x: middle + (i % 2 ? 7 : -7), y: floor + 1, z: z + 7 * Math.floor(i / 2) }))
  return { middle, all, end: z + 7 * Math.ceil(mobs.length / 2) }
}

function show({ what, id, x, y, z }, middle) {
  const at = { x, y, z, dimension: world }
  if (what === 'block') {
    // (Plants want soil below them.)
    for (const stand of ['minecraft:polished_diorite', 'minecraft:grass_block', 'minecraft:sand']) {
      server.setBlock({ ...at, y: y - 1 }, stand)
      server.setBlock(at, id)
      if (server.getBlock(at)?.startsWith(id)) return
    }
  } else if (what === 'item') {
    const west = x < middle
    server.setBlock({ ...at, x: x + (west ? -1 : 1) }, 'minecraft:birch_planks')
    server.spawnEntity('minecraft:glow_item_frame', at, `{Facing:${west ? 5 : 4}b,Fixed:1b,Invulnerable:1b,Item:{id:"${id}",count:1}}`)
  } else {
    const yaw = x < middle ? -90 : 90
    server.spawnEntity(id, { ...at, x: x + 0.5, z: z + 0.5, yaw }, `{NoAI:1b,Silent:1b,Invulnerable:1b,PersistenceRequired:1b,Rotation:[${yaw}f,0f]}`)
  }
}

// Put a hall up, or anew when the plugin brings other things now.
async function build(collection) {
  const { id, version } = collection
  const known = halls()
  const hall = known[id]?.hall ?? Object.keys(known).length
  const { middle, all, end } = plan(collection, hall)
  const sign = `${version} ${count(collection)}`
  if (known[id]?.sign === sign) return middle
  const long = Math.max(end, known[id]?.end ?? 0)
  const chunks = []
  for (let z = 0; z <= long + 16; z += 16) for (const x of [-16, 0]) chunks.push({ dimension: world, x: (middle + x) / 16, z: z / 16 })
  server.holdChunks(chunks)
  while (!chunks.every(c => server.isLoaded({ x: c.x * 16, y: floor, z: c.z * 16, dimension: world }))) await sleep(1)
  const [from, to] = [{ x: middle - 12, y: floor + 1, z: 0, dimension: world }, { x: middle + 12, y: floor + 5, z: long, dimension: world }]
  for (const e of server.entities(world)) if (e.kind !== 'minecraft:player' && Math.abs(e.location.x - middle) < HALL / 2) server.removeEntity(e)
  for (let z = from.z; z <= to.z; z += 64) server.fillBlocks({ ...from, z }, { ...to, z: Math.min(z + 63, to.z) }, 'minecraft:air')
  for (let z = 1; z < end; z += 5) server.setBlock({ x: middle, y: floor, z, dimension: world }, 'minecraft:sea_lantern')
  for (let i = 0; i < all.length; i += EACH) {
    for (const piece of all.slice(i, i + EACH)) {
      try {
        show(piece, middle)
      } catch (why) {
        console.warn(`${piece.id} cannot be shown: ${why.message}`)
      }
    }
    await sleep(1)
  }
  storage.set('halls', { ...halls(), [id]: { hall, sign, end } })
  remember(collection, hall)
  after(200, () => server.releaseChunks(chunks)) // (Until who asked for it is there.)
  return middle
}

function remember(collection, hall) {
  for (const piece of plan(collection, hall).all) if (piece.what !== 'entity') pieces.set(key(piece), piece)
}

async function visit(player, collection) {
  const { id, name } = collection
  if (building.has(id)) return server.sendMessage(player, '§7This hall is being put up: try again in a moment.')
  building.add(id)
  try {
    const middle = await build(collection)
    if (!server.onlinePlayers().some(p => p.id === player.id)) return
    const { location } = server.getPlayer(player)
    if (!inside(location)) storage.set(`home:${player.uuid}`, { ...location, dimension: server.dimensions().find(d => JSON.stringify(d.dimension) === JSON.stringify(location.dimension)).id })
    server.teleport(player, { x: middle + 0.5, y: floor + 1, z: 1.5, yaw: 0, pitch: 0, dimension: world })
    server.sendTitle(player, `§6${name}`, count(collection), 10, 50, 10)
  } finally {
    building.delete(id)
  }
}

function leave(player) {
  if (!inside(player.location)) return server.sendMessage(player, '§7You are not in the museum.')
  const home = storage.get(`home:${player.uuid}`)
  const there = home && server.dimensions().find(d => d.id === home.dimension)
  server.teleport(player, there ? { ...home, dimension: there.dimension } : server.spawnLocation())
  storage.delete(`home:${player.uuid}`)
}

// What a player points at, if it is a piece.
function lookedAt(player) {
  const eye = server.eyeLocation(player)
  if (!eye) return
  const [yaw, pitch] = [eye.yaw, eye.pitch].map(a => (a * Math.PI) / 180)
  const direction = { x: -Math.sin(yaw) * Math.cos(pitch), y: -Math.sin(pitch), z: Math.cos(yaw) * Math.cos(pitch) }
  const hit = server.raycast(eye, direction, 12, { blocks: true, entities: true }, player)?.target
  return hit && piece(hit.tag === 'block' ? hit.val : { entity: hit.val })
}

function piece({ pos, entity }) {
  if (pos) return pieces.get(key(pos)) ?? pieces.get(key({ ...pos, y: pos.y - 1 }))
  return entity.kind === 'minecraft:glow_item_frame' ? pieces.get(key(entity.location)) : entity.kind.startsWith('minecraft:') ? undefined : { what: 'entity', id: entity.kind }
}

// A click on a piece: in creative mode there is a copy of it.
function take(player, hand, found) {
  if (hand !== 'main-hand' || !found || found.what === 'entity' || player.gameMode !== 'creative') return
  try {
    server.giveItem(player, found.id)
  } catch {
    server.sendMessage(player, `§7${found.id} is no item.`)
  }
}

export default plugin({
  description: 'A museum of what all plugins bring',
  commands: {
    museum: {
      description: 'See what the plugins of this server bring',
      async run({ player, args: [which], reply }) {
        if (!player) return reply('Only for players.')
        if (which === 'leave') return leave(player)
        const all = collections()
        const chosen = all.find(c => c.id === which)
        if (chosen) return visit(player, chosen)
        if (which) return reply(`§cNo plugin ${which} brings anything to see.`)
        if (!all.length) return reply('§7The plugins of this server bring no blocks, items or mobs.')
        const here = inside(player.location)
        const buttons = all.map(c => `${c.name} (${c.blocks.length + c.items.length + c.mobs.length})`)
        const pictures = all.map(c => ((first => first && { item: first })(c.items[0] ?? c.blocks[0])))
        const answer = await ask(player, { buttons: { title: 'The museum', body: 'Whose hall would you like to see?', buttons: here ? [...buttons, 'Leave the museum'] : buttons, pictures } })
        if (answer === undefined) return
        return answer < all.length ? visit(player, all[answer]) : leave(server.getPlayer(player))
      },
    },
  },
  enable() {
    world = (server.dimensions().find(d => d.id === 'museum:halls') ?? {}).dimension
      ?? server.createWorld({ name: 'halls', ground: { flat: [{ block: 'minecraft:bedrock', height: 1 }, { block: 'minecraft:smooth_quartz', height: 2 }] }, biome: 'minecraft:the_void' })
    floor = server.dimensions().find(d => JSON.stringify(d.dimension) === JSON.stringify(world)).lowest + 2
    const all = collections()
    for (const [id, { hall }] of Object.entries(halls())) {
      const collection = all.find(c => c.id === id)
      if (collection) remember(collection, hall)
    }
    every(4, () => {
      for (const player of server.onlinePlayers().filter(p => inside(p.location))) {
        const found = lookedAt(player)
        const before = reading.get(player.id)
        reading.set(player.id, found?.id)
        if (found) server.sendActionBar(player, `§e${server.nameOf(found.what, found.id, server.playerLanguage(player))} §7${found.id}`)
        else if (before) server.sendActionBar(player, '')
      }
    })
  },
  onQuit: player => void reading.delete(player.id),
  // Nothing here is broken, moved, hurt or put to use.
  onBlockBreak: (player, pos) => !inside(pos),
  onBlockPlace: (player, pos) => !inside(pos),
  onExplode: at => !inside(at),
  onEntityDamage: entity => !inside(entity.location),
  onDamage: player => !inside(player.location),
  onInteract(player, hand, item, pos) {
    if (!pos || !inside(pos)) return
    take(player, hand, piece({ pos }))
    return false
  },
  onInteractEntity(player, entity, hand) {
    if (!inside(entity.location)) return
    take(player, hand, piece({ entity }))
    return false
  },
})
