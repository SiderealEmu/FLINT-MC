// Blocks that a Java resource pack gives a look of their own, as a Bedrock player gets them: each look is a block of
// Flint's own in StartGame, with an item, its shape and pictures are in the pack, and it stands where the state stands.
//   node blooks.js make <plugins folder>      (writes the pack "notes.zip" there; then start the server)
//   node blooks.js <port> <console file>      (flat world, [looks] style = "off", in the folder of bedrock-protocol)
const fs = require('fs')
const path = require('path')
const zlib = require('zlib')

const crc = b => { let c = ~0; for (const x of b) { c ^= x; for (let k = 0; k < 8; k++) c = c & 1 ? c >>> 1 ^ 0xedb88320 : c >>> 1 } return ~c >>> 0 }
function png(w, h, at) {
  const part = (kind, data) => { const b = Buffer.concat([Buffer.from(kind), data]), n = Buffer.alloc(4), s = Buffer.alloc(4); n.writeUInt32BE(data.length); s.writeUInt32BE(crc(b)); return Buffer.concat([n, b, s]) }
  const head = Buffer.alloc(13); head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head.set([8, 6, 0, 0, 0], 8)
  const rows = []
  for (let y = 0; y < h; y++) { rows.push(0); for (let x = 0; x < w; x++) rows.push(...at(x, y)) }
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), part('IHDR', head), part('IDAT', zlib.deflateSync(Buffer.from(rows))), part('IEND', Buffer.alloc(0))])
}

// Files as a zip, not packed any smaller.
function zip(files) {
  const all = [], list = []
  let at = 0
  for (const [name, data] of files) {
    const n = Buffer.from(name), local = Buffer.alloc(30), central = Buffer.alloc(46)
    local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4); local.writeUInt32LE(crc(data), 14); local.writeUInt32LE(data.length, 18); local.writeUInt32LE(data.length, 22); local.writeUInt16LE(n.length, 26)
    central.writeUInt32LE(0x02014b50, 0); central.writeUInt16LE(20, 4); local.copy(central, 6, 4, 30); central.writeUInt32LE(at, 42)
    all.push(local, n, data); list.push(central, n); at += 30 + n.length + data.length
  }
  const end = Buffer.alloc(22), middle = Buffer.concat(list)
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(files.length, 8); end.writeUInt16LE(files.length, 10); end.writeUInt32LE(middle.length, 12); end.writeUInt32LE(at, 16)
  return Buffer.concat([...all, middle, end])
}

function make(plugins) {
  const files = []
  const put = (name, what) => files.push([name, Buffer.isBuffer(what) ? what : Buffer.from(JSON.stringify(what))])
  put('pack.mcmeta', { pack: { description: 'Notes that look like other things', min_format: 90, max_format: 999 } })
  const cube = name => ({ parent: 'block/cube_all', textures: { all: name } })
  // Note 1: a cube of four colours. 2: a lamp on a foot that stands to the east, half as high. 3: glass. 4: nothing at all.
  const variants = { '': { model: 'block/note_block' } }
  for (const powered of ['true', 'false']) {
    const of = (note, look) => { variants[`instrument=harp,note=${note},powered=${powered}`] = look }
    of(1, { model: 'notes:block/quarters' }); of(2, { model: 'notes:block/foot', y: 90 }); of(3, { model: 'notes:block/pane' }); of(4, { model: 'notes:block/none' })
  }
  const all = Object.entries(variants).filter(([k]) => k)
  // (A pack has to name every state. Those of which this one has nothing to say look as ever.)
  for (const i of ['harp', 'basedrum', 'snare', 'hat', 'bass', 'flute', 'bell', 'guitar', 'chime', 'xylophone', 'iron_xylophone', 'cow_bell', 'didgeridoo', 'bit', 'banjo', 'pling']) {
    for (let n = 0; n < 25; n++) if (i !== 'harp' || n < 1 || n > 4) all.push([`instrument=${i},note=${n}`, { model: 'block/note_block' }])
  }
  put('assets/minecraft/blockstates/note_block.json', { variants: Object.fromEntries(all) })
  put('assets/notes/models/block/quarters.json', cube('notes:block/quarters'))
  put('assets/notes/models/block/pane.json', cube('notes:block/pane'))
  put('assets/notes/models/block/none.json', { textures: { particle: 'notes:block/quarters' }, elements: [] })
  const faces = (names, texture) => Object.fromEntries(names.map(f => [f, { texture }]))
  const six = ['down', 'up', 'north', 'south', 'west', 'east']
  put('assets/notes/models/block/foot.json', { textures: { foot: 'notes:block/quarters', lamp: 'notes:block/pane', particle: '#foot' }, elements: [
    { from: [6, 0, 0], to: [10, 6, 4], faces: faces(six, '#foot') },
    { from: [4, 6, 0], to: [12, 12, 6], faces: faces(six, '#lamp') }] })
  put('assets/notes/textures/block/quarters.png', png(16, 16, (x, y) => [x < 8 ? 220 : 30, y < 8 ? 200 : 40, x < 8 === y < 8 ? 60 : 200, 255]))
  put('assets/notes/textures/block/pane.png', png(16, 16, (x, y) => x === 0 || y === 0 || x === 15 || y === 15 ? [240, 240, 255, 255] : [0, 0, 0, 0]))
  fs.writeFileSync(path.join(plugins, 'notes.zip'), zip(files))
}

if (process.argv[2] === 'make') {
  make(process.argv[3])
  process.exit(0)
}

const bedrock = require('bedrock-protocol')
const [port, consoleFile] = [+process.argv[2], process.argv[3]]
const results = []
const check = (name, ok, detail) => results.push([name, !!ok, detail || ''])
const short = v => String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 700)
const sleep = ms => new Promise(ok => setTimeout(ok, ms))
const plain = t => t && typeof t === 'object' && 'type' in t && 'value' in t ? (t.type === 'list' ? t.value.value.map(v => plain({ type: t.value.type, value: v })) : t.type === 'compound' ? Object.fromEntries(Object.entries(t.value).map(([k, v]) => [k, plain(v)])) : t.value) : t

function unzip(buf) {
  const files = {}
  let end = buf.length - 22
  while (end >= 0 && buf.readUInt32LE(end) !== 0x06054b50) end--
  let at = end < 0 ? 0 : buf.readUInt32LE(end + 16)
  for (let i = end < 0 ? 0 : buf.readUInt16LE(end + 10); i > 0; i--) {
    const local = buf.readUInt32LE(at + 42), data = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28)
    const raw = buf.subarray(data, data + buf.readUInt32LE(at + 20))
    files[buf.toString('utf8', at + 46, at + 46 + buf.readUInt16LE(at + 28))] = buf.readUInt16LE(at + 10) === 8 ? zlib.inflateRawSync(raw) : raw
    at += 46 + buf.readUInt16LE(at + 28) + buf.readUInt16LE(at + 30) + buf.readUInt16LE(at + 32)
  }
  return files
}

// The network id of a block without states (see bplugin.js).
function blockHash(name) {
  const n = Buffer.from(name)
  let h = 0x811c9dc5
  for (const x of Buffer.concat([Buffer.from([10, 0, 0, 8, 4, 0]), Buffer.from('name'), Buffer.from([n.length & 255, n.length >> 8]), n, Buffer.from([10, 6, 0]), Buffer.from('states'), Buffer.from([0, 0])])) h = Math.imul(h ^ x, 0x01000193) >>> 0
  return h
}
// As it stands in the list of blocks of a piece of land.
function inLand(id) {
  let v = ((id | 0) << 1 ^ (id | 0) >> 31) >>> 0
  const out = []
  for (; v > 127; v >>>= 7) out.push(v & 127 | 128)
  return Buffer.from([...out, v])
}

async function join(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', des => { const n = des.data.name; (c.got[n] = c.got[n] || []).push(des.data.params) })
  c.on('error', e => console.log('ERR', e && e.message))
  const write = c.write.bind(c), id = u => { const h = u.replace(/-/g, ''), t = s => s.match(/../g).reverse().join(''), x = t(h.slice(0, 16)) + t(h.slice(16)); return `${x.slice(0, 8)}-${x.slice(8, 12)}-${x.slice(12, 16)}-${x.slice(16, 20)}-${x.slice(20)}` }
  c.write = (n, params) => { if (n !== 'resource_pack_client_response') write(n, params) }
  const answer = (status, name, ids) => write('resource_pack_client_response', { response_status: status, response_status_name: name, resourcepackids: ids || [] })
  c.pack = []
  c.once('resource_packs_info', p => answer('send_packs', 'downloading', p.texture_packs.map(t => `${id(t.uuid)}_${t.version}`)))
  c.on('resource_pack_data_info', p => { c.wanted = p.chunk_count; write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: 0 }) })
  c.on('resource_pack_chunk_data', p => {
    c.pack.push(Buffer.from(p.payload))
    if (c.pack.length < c.wanted) write('resource_pack_chunk_request', { pack_id: p.pack_id, chunk_index: c.pack.length })
    else answer('have_all_packs', 'downloadingfinished')
  })
  c.once('resource_pack_stack', () => answer('completed', 'resourcepackstackfinished'))
  c.once('start_game', p => { c.start = p; c.queue('request_chunk_radius', { chunk_radius: 6 }) })
  await new Promise(ok => c.once('spawn', ok))
  await sleep(1500)
  return c
}

async function main() {
  const say = async line => { fs.appendFileSync(consoleFile, line + '\n'); await sleep(500) }
  const c = await join('BedLook')
  const files = unzip(Buffer.concat(c.pack))
  const defs = new Map((c.start.block_properties || []).filter(b => b.name.startsWith('flint:block_look_')).map(b => [b.name, plain(b.state)]))
  const items = ((c.got.item_registry || [])[0] || {}).itemstates || c.start.itemstates || []
  check('the looks are blocks of the game', defs.size >= 4, short([...defs.keys()]))
  const numbers = [...defs.values()].map(d => d.vanilla_block_data.block_id)
  check('each has an item with the number that goes with its own', defs.size && [...defs].every(([n, d]) => items.some(i => i.name === n && i.runtime_id === 255 - d.vanilla_block_data.block_id)) && new Set(numbers).size === numbers.length, short(items.filter(i => i.name.startsWith('flint:block_look')).slice(0, 4)))
  const tiles = JSON.parse(files['textures/terrain_texture.json']).texture_data
  const missing = []
  for (const [n, d] of defs) {
    const parts = d.components, shape = parts['minecraft:geometry'].identifier
    if (shape !== 'minecraft:geometry.full_block' && !files[`models/blocks/${shape.replace('geometry.', '')}.geo.json`]) missing.push(n + ' ' + shape)
    for (const m of Object.values(parts['minecraft:material_instances'].materials)) if (!tiles[m.texture] || !files[tiles[m.texture].textures + '.png']) missing.push(n + ' ' + m.texture)
  }
  check('their shapes and pictures are in the pack', defs.size && !missing.length, short(missing))

  // What stands in the world.
  const me = c.start.player_position, at = { x: Math.floor(me.x), y: Math.floor(me.y) + 2, z: Math.floor(me.z) + 3 }
  const put = async block => {
    c.got.update_block = []
    await say(`setblock ${at.x} ${at.y} ${at.z} ${block}`)
    const u = (c.got.update_block || []).filter(b => b.position.x === at.x && b.position.y === at.y && b.position.z === at.z && !b.layer).pop()
    return u && u.block_runtime_id >>> 0
  }
  const byId = new Map([...defs].map(([n, d]) => [blockHash(n), d]))
  const of = async block => byId.get(await put(block))
  const cube = await of('note_block[note=1]'), foot = await of('note_block[note=2]'), pane = await of('note_block[note=3]'), none = await of('note_block[note=4]')
  const render = d => d && d.components['minecraft:material_instances'].materials['*'].render_method
  check('a note with a cube of its own', cube && cube.components['minecraft:geometry'].identifier === 'minecraft:geometry.full_block' && render(cube) === 'opaque', short(cube))
  const geo = foot && JSON.parse(files[`models/blocks/${foot.components['minecraft:geometry'].identifier.replace('geometry.', '')}.geo.json`])
  const boxes = geo && geo['minecraft:geometry'][0].bones[0].cubes.map(b => [b.origin, b.size])
  // (To the north in the model, turned a quarter with the clock: to the east. Bedrock counts from the middle, x the other way.)
  check('one that is turned', short(boxes) === short([[[-8, 0, -2], [4, 6, 4]], [[-8, 6, -4], [6, 6, 8]]]), short(boxes))
  check('one that light goes through', pane && render(pane) && render(pane) !== 'opaque', short(pane))
  check('one that is not to be seen', none && render(none) && render(none) !== 'opaque', short(none))
  const plainNote = await put('note_block[note=5]')
  check('a note that the pack leaves alone is the game\'s', plainNote === blockHash('minecraft:noteblock'), String(plainNote))
  check('a pushed one looks the same', byId.get(await put('note_block[note=1,powered=true]')) === cube, '')

  // Whoever comes later sees them in the land.
  await put('note_block[note=2]')
  const id = [...byId].find(([, d]) => d === foot)
  const d = await join('BedLooks')
  const land = [...(d.got.level_chunk || []).map(p => p.payload), ...(d.got.subchunk || []).flatMap(p => (p.entries || []).map(e => e.payload))].filter(Boolean)
  check('it is in the land that comes at joining', id && land.some(b => Buffer.from(b).includes(inLand(id[0]))), `${land.length} pieces`)
  d.close()
  await say(`setblock ${at.x} ${at.y} ${at.z} air`)
  report()
  c.close()
  process.exit(results.every(r => r[1]) ? 0 : 1)
}
function report() {
  for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' -- ' + d))
  console.log(`${results.filter(r => r[1]).length}/${results.length} passed`)
}
process.on('uncaughtException', e => { report(); console.log('FAIL ' + (e.stack || e)); process.exit(1) })
process.on('unhandledRejection', e => { report(); console.log('FAIL ' + ((e && e.stack) || e)); process.exit(1) })
main()
setTimeout(() => { report(); console.log('TIMEOUT'); process.exit(1) }, 60000)
