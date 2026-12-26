// Player heads with a skin of their own for a Bedrock player (Geyser's way; Bedrock's block has one
// face only): each has a stand-in who is only a head, invisible until its skin came on a player list
// entry that is taken off the list again at once. It goes with its block, with another profile it is
// another one, out of reach it goes and comes back, and so it does with a journey to the Nether.
// The skins are served by this script: the server's flint.toml needs, beside RCON and
// `online_mode = false`,
//     [skins]
//     texture_hosts = ["127.0.0.1:<skin port>"]
// usage: node bhead.js <bedrock port> <rcon port> <skin port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const http = require('http')
const zlib = require('zlib')
const port = +process.argv[2], rconPort = +process.argv[3], skinPort = +process.argv[4], rconPass = process.argv[5] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

// ---- The skins: 64x64 pictures all of one colour, `/texture/<rrggbb>`. ----
function png(rgb) {
  const chunk = (type, data) => {
    const head = Buffer.alloc(8), body = Buffer.concat([Buffer.from(type), data]), end = Buffer.alloc(4)
    head.writeUInt32BE(data.length, 0)
    end.writeUInt32BE(zlib.crc32(body), 0)
    return Buffer.concat([head.slice(0, 4), body, end])
  }
  const size = Buffer.alloc(13)
  size.writeUInt32BE(64, 0); size.writeUInt32BE(64, 4); size[8] = 8; size[9] = 6
  const row = Buffer.concat([Buffer.from([0]), ...Array(64).fill(Buffer.from([...rgb, 255]))])
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', size), chunk('IDAT', zlib.deflateSync(Buffer.concat(Array(64).fill(row)))), chunk('IEND', Buffer.alloc(0))])
}
let served = 0
http.createServer((q, a) => {
  served++
  const colour = /^\/texture\/([0-9a-f]{6})$/.exec(q.url)
  if (!colour) { a.writeHead(404); return a.end() }
  a.end(png([...Buffer.from(colour[1], 'hex')]))
}).listen(skinPort, '127.0.0.1')
const profile = colour => `profile:{id:[I;1,2,3,4],name:"",properties:[{name:"textures",value:"${Buffer.from(JSON.stringify({ textures: { SKIN: { url: `http://127.0.0.1:${skinPort}/texture/${colour}` } } })).toString('base64')}"}]}`

function rconClient() {
  const s = net.connect(rconPort, '127.0.0.1')
  let buf = Buffer.alloc(0), id = 0
  const waiting = new Map()
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= buf.readInt32LE(0) + 4) {
      const n = buf.readInt32LE(0), rid = buf.readInt32LE(4), body = buf.slice(12, n + 2).toString()
      buf = buf.slice(n + 4)
      const w = waiting.get(rid)
      if (w) { waiting.delete(rid); w(body) }
    }
  })
  const send = (kind, text) => new Promise(resolve => {
    const b = Buffer.from(text + '\0\0'), h = Buffer.alloc(12)
    h.writeInt32LE(b.length + 8, 0); h.writeInt32LE(++id, 4); h.writeInt32LE(kind, 8)
    waiting.set(id, resolve); s.write(Buffer.concat([h, b]))
  })
  return { login: () => send(3, rconPass), cmd: t => send(2, t), close: () => s.end() }
}

// ---- PlayerList (id 63), read by hand (as in bmannequin.js). ----
function decodeList(b, at) {
  let i = 0
  const uv = () => { let v = 0n, s = 0n, x; do { x = b[i++]; v |= BigInt(x & 0x7f) << s; s += 7n } while (x & 0x80); return v }
  const zz = () => { const u = uv(); return (u >> 1n) ^ -(u & 1n) }
  uv()
  const out = []
  for (let n = Number(uv()); n > 0; n--) {
    const action = Number(uv())
    i++ // legacy action byte
    const uuid = b.slice(i, i + 16).toString('hex'); i += 16
    if (action === 1) { out.push({ add: true, uuid, id: zz(), at, raw: b.slice(i) }); break }
    out.push({ add: false, uuid, at })
  }
  return out
}

const name = 'BedMilliner'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = { list: [] }
const t0 = Date.now()
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push({ ...d.data.params, _at: Date.now() - t0 }) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })
const readPacket = c.readPacket.bind(c)
c.readPacket = buf => {
  let h = 0, s = 0, i = 0, x
  do { x = buf[i++]; h |= (x & 0x7f) << s; s += 7 } while (x & 0x80 && i < 5)
  if ((h & 0x3ff) !== 63) return readPacket(buf)
  try { got.list.push(...decodeList(buf, Date.now() - t0)) } catch (e) { results.push(['player list decode', false, e.message]) }
}

const st = { pos: null }
let tick = 0n
function input() {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}
c.on('move_player', p => { if (st.pos && p.mode === 'teleport') st.pos = { ...p.position } })
c.on('change_dimension', p => {
  st.pos = { ...p.position }
  setTimeout(() => c.queue('player_action', { runtime_entity_id: got.start_game[0].runtime_entity_id, action: 'dimension_change_ack', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 }), 300)
})

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' || pass ? '' : ' ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}

c.once('spawn', async () => {
  const sg = got.start_game[0]
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  st.pos = { ...sg.player_position }
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const x = Math.floor(sg.player_position.x), y = Math.round(sg.player_position.y - 1.62), z = Math.floor(sg.player_position.z)
  for (const line of ['gamerule spawn_mobs false', 'gamerule spawn_monsters false', 'kill @e[type=!player]', `fill ${x - 6} ${y} ${z - 6} ${x + 6} ${y + 4} ${z + 6} air`, `tp ${name} ${x + 0.5} ${y} ${z + 0.5}`]) await rcon.cmd(line)
  await sleep(500)

  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const count = n => (got[n] || []).length
  const near = (p, to) => p && ['x', 'y', 'z'].every((k, i) => Math.abs(p.position[k] - to[i]) < 1e-3)
  // Do something; what came of it.
  const after = async (line, wait) => {
    const had = { adds: count('add_player'), goes: count('remove_entity'), list: got.list.length }
    const answer = line && await rcon.cmd(line)
    await sleep(wait || 1500)
    return { answer, adds: got.add_player ? got.add_player.slice(had.adds) : [], goes: (got.remove_entity || []).slice(had.goes).map(p => BigInt(p.entity_id_self)), list: got.list.slice(had.list) }
  }
  const pixels = raw => {
    const i = raw.indexOf(Buffer.from([64, 0, 0, 0, 64, 0, 0, 0, 0x80, 0x80, 1]))
    return i < 0 ? null : raw.slice(i + 11, i + 11 + 16384)
  }
  const wears = (r, id, colour) => {
    const add = r.list.find(e => e.add && e.id === id), px = add && pixels(add.raw)
    const at = (u, v) => px.slice((v * 64 + u) * 4, (v * 64 + u) * 4 + 4).toString('hex')
    return px && at(9, 9) === colour + 'ff' && at(40, 9) === colour + 'ff' && at(20, 20) === '00000000' && add.raw.includes(Buffer.from('geometry.humanoid.customskull'))
  }

  // ---- On the floor. ----
  let r = await after(`setblock ${x + 2} ${y} ${z + 3} player_head[rotation=4]{${profile('ff0000')}}`)
  let p = r.adds[0]
  const id = p && BigInt(p.runtime_id)
  check('a head with a skin has one stand-in', r.adds.length === 1 && p.username === '', short([r.answer, r.adds.length]))
  check('where the block is, looking as it does', near(p, [x + 2.5, y - 0.01, z + 3.5]) && p.head_yaw === 270, short(p && [p.position, p.head_yaw]))
  check('nothing that can be clicked on, invisible at first', p && meta(p, 'boundingbox_width') < 0.01 && meta(p, 'boundingbox_height') < 0.01 && meta(p, 'flags').invisible, short(p && p.metadata))
  check('it wears the skin of the head, and only there', p && wears(r, id, 'ff0000'), short(r.list.map(e => [e.add, e.at])))
  const add = r.list.find(e => e.add && e.id === id)
  check('it is never seen on the list of players', add && r.list.some(e => !e.add && e.uuid === add.uuid && e.at - add.at < 50), short(r.list.map(e => [e.add, e.at])))
  const seen = (got.set_entity_data || []).filter(q => BigInt(q.runtime_entity_id) === id)
  check('and it is seen once the skin is there', add && seen.length === 1 && !meta(seen[0], 'flags').invisible && seen[0]._at >= add.at + 200, short(seen))

  // ---- On a wall; the same picture is fetched only once; a head without a profile. ----
  await rcon.cmd(`setblock ${x - 3} ${y + 1} ${z + 3} stone`)
  const fetched = served
  r = await after(`setblock ${x - 3} ${y + 1} ${z + 2} player_wall_head[facing=north]{${profile('ff0000')}}`)
  check('one on a wall hangs there', near(r.adds[0], [x - 2.5, y + 1.24, z + 2.74]) && r.adds[0].head_yaw === 180, short(r.adds[0] && [r.adds[0].position, r.adds[0].head_yaw]))
  check('the same skin is not fetched again', served === fetched && r.adds[0] && wears(r, BigInt(r.adds[0].runtime_id), 'ff0000'), short([served, fetched]))
  const wall = r.adds[0] && BigInt(r.adds[0].runtime_id)
  r = await after(`setblock ${x - 1} ${y} ${z + 3} player_head`)
  check('a plain head has none', r.adds.length === 0, short(r.adds.length))

  // ---- Another profile, another block, no block. ----
  r = await after(`data modify block ${x + 2} ${y} ${z + 3} profile set value {${profile('00ff00').slice(9, -1)}}`, 2500)
  p = r.adds[0]
  check('with another profile it is somebody else', r.adds.length === 1 && r.goes.includes(id) && wears(r, BigInt(p.runtime_id), '00ff00'), short([r.answer, r.adds.length, r.goes]))
  const other = p && BigInt(p.runtime_id)
  r = await after(`setblock ${x + 2} ${y} ${z + 3} air`)
  check('it goes with its block', r.goes.length === 1 && r.goes[0] === other && !r.adds.length, short([r.goes, other]))

  // ---- Far away and back; the Nether and back. ----
  r = await after(`tp ${name} ${x + 60.5} ${y} ${z + 0.5}`)
  check('far away there is none', r.goes.includes(wall), short([r.goes, wall]))
  r = await after(`tp ${name} ${x + 0.5} ${y} ${z + 0.5}`, 2500)
  check('and it is there when the player is back', r.adds.length === 1 && wears(r, BigInt(r.adds[0].runtime_id), 'ff0000'), short(r.adds.length))
  const back = r.adds[0] && BigInt(r.adds[0].runtime_id)
  r = await after(`execute in the_nether run tp ${name} 0.5 100 0.5`, 3000)
  check('a journey to the Nether takes it away', r.goes.includes(back) && !r.adds.length, short([r.goes, back]))
  r = await after(`execute in overworld run tp ${name} ${x + 0.5} ${y} ${z + 0.5}`, 4000)
  check('and the way back brings it', r.adds.length === 1 && wears(r, BigInt(r.adds[0].runtime_id), 'ff0000'), short(r.adds.length))

  // ---- A hall of them: the nearest 128. ----
  await rcon.cmd(`setblock ${x - 3} ${y + 1} ${z + 2} air`)
  await rcon.cmd(`fill ${x - 6} ${y} ${z - 6} ${x + 6} ${y} ${z + 6} air`)
  r = await after(`fill ${x - 6} ${y} ${z - 6} ${x + 6} ${y} ${z + 6} player_head{${profile('0000ff')}}`, 5000)
  const all = r.adds.map(a => Math.hypot(a.position.x - x - 0.5, a.position.z - z - 0.5))
  check('of a hall full of heads the nearest 128 have one', r.adds.length === 128 && Math.max(...all) < 6.9 && r.adds.every(a => wears(r, BigInt(a.runtime_id), '0000ff')), short([r.answer, r.adds.length, Math.max(...all)]))
  r = await after(`fill ${x - 6} ${y} ${z - 6} ${x + 6} ${y} ${z + 6} air`)
  check('and all go with it', r.goes.length === 128, short(r.goes.length))
  rcon.close()
  finish()
})
setTimeout(() => { results.push(['done in time', false, '']); finish() }, 60000)
