// Bedrock mannequins against a creative-mode Flint with RCON on (Geyser's mapping; Bedrock
// has no mannequin): a mannequin is another player with no name of its own (AddPlayer at its
// feet, its custom name as the name tag), its skin comes a moment later on a player list
// entry that is taken off the list again at once, so it never shows among the players; a
// changed profile sends the skin again; poses show as sneaking, swimming and gliding with
// Java's sizes; a falling one moves with a player's origin (its eyes); equipment, health,
// hurt and death go as for any mob, and a killed one goes away.
// usage: node bmannequin.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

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

// ---- PlayerList (id 63), read by hand: the entry's action, uuid bytes, unique id, and
// the raw rest (the skin is in it). ----
function decodeList(b, at) {
  const o = { i: 0 }
  const uv = () => { let v = 0n, s = 0n, x; do { x = b[o.i++]; v |= BigInt(x & 0x7f) << s; s += 7n } while (x & 0x80); return v }
  const zz = () => { const u = uv(); return (u >> 1n) ^ -(u & 1n) }
  if ((Number(uv()) & 0x3ff) !== 63) return null
  const out = []
  const n = Number(uv())
  for (let k = 0; k < n; k++) {
    const action = Number(uv())
    o.i++ // legacy action byte
    const uuid = b.slice(o.i, o.i + 16).toString('hex'); o.i += 16
    if (action === 1) {
      const id = zz()
      out.push({ add: true, uuid, id, at, raw: b.slice(o.i) })
      break // one entry is all the server sends for a figure; the rest is the skin
    }
    out.push({ add: false, uuid, at })
  }
  return out
}

const name = 'BedTailor'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = { list: [] }
const t0 = Date.now()
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push({ ...d.data.params, _at: Date.now() - t0 }) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })
// Take the player list before the library reads it its own (older) way.
const readPacket = c.readPacket.bind(c)
c.readPacket = buf => {
  let h = 0, s = 0, i = 0, x
  do { x = buf[i++]; h |= (x & 0x7f) << s; s += 7 } while (x & 0x80 && i < 5)
  if ((h & 0x3ff) !== 63) return readPacket(buf)
  try { got.list.push(...(decodeList(buf, Date.now() - t0) || [])) } catch (e) { results.push(['player list decode', false, e.message]) }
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

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' ? '' : ' ' + v)); ok = ok && pass }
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
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`op ${name}`)
  await rcon.cmd(`gamemode creative ${name}`)
  await rcon.cmd('gamerule spawn_mobs false')
  await rcon.cmd('gamerule spawn_monsters false')
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 4} ${fy} ${fz - 4} ${fx + 10} ${fy + 8} ${fz + 10} air`)
  await rcon.cmd(`fill ${fx - 4} ${fy - 1} ${fz - 4} ${fx + 10} ${fy - 1} ${fz + 10} stone`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await sleep(600)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const count = n => (got[n] || []).length
  const since = (n, from) => (got[n] || []).slice(from)
  const datas = id => (got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const lastData = (id, key) => { const m = datas(id).flatMap(p => p.metadata).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
  const near = (a, b, e) => Math.abs(a - b) < (e || 1e-3)
  const entries = (id, from) => got.list.slice(from || 0).filter(e => e.add ? e.id === id : true)
  // Summon one; returns its add_player packet, the one nearest to where it was put.
  const summon = async (x, y, z, nbt, wait) => {
    const n = count('add_player')
    await rcon.cmd(`summon mannequin ${x.toFixed(2)} ${y.toFixed(2)} ${z.toFixed(2)} ${nbt || '{}'}`)
    await sleep(wait || 600)
    const d = q => Math.hypot(q.position.x - x, q.position.z - z)
    return since('add_player', n).filter(q => d(q) < 1.5).sort((a, b) => d(a) - d(b))[0]
  }
  const skinOf = (id, from) => {
    const list = got.list.slice(from || 0)
    const add = list.find(e => e.add && e.id === id)
    const remove = add && list.find(e => !e.add && e.uuid === add.uuid && e.at >= add.at)
    return { add, remove }
  }

  // ---- A plain mannequin. ----
  let nl = got.list.length, ne = count('add_entity')
  const [ax, az] = [fx + 2.5, fz + 2.5]
  let p = await summon(ax, fy, az, '{Tags:["a"]}')
  const a = p && BigInt(p.runtime_id)
  check('a mannequin is a player to Bedrock, not an actor', p && !since('add_entity', ne).some(q => !/slime/.test(q.entity_type)), short(p && [p.username, p.runtime_id, since('add_entity', ne).map(q => q.entity_type)]))
  check('at its feet, with no name of its own', p && near(p.position.x, ax) && near(p.position.y, fy) && near(p.position.z, az) && p.username === '', short(p && [p.position, p.username]))
  check('no name tag; a player\'s box and size; standing', p && meta(p, 'nametag') === '' && near(meta(p, 'boundingbox_width'), 0.6) && near(meta(p, 'boundingbox_height'), 1.8) && meta(p, 'scale') === 1 && meta(p, 'flags') && !meta(p, 'flags').sneaking, short(p && [meta(p, 'nametag'), meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height'), meta(p, 'flags')]))
  const hp = (got.update_attributes || []).filter(q => BigInt(q.runtime_entity_id) === a).flatMap(q => q.attributes).find(x => x.name === 'minecraft:health')
  check('its health, 20 of 20', hp && hp.current === 20 && hp.max === 20, short(hp))
  let sk = skinOf(a, nl)
  check('its skin comes on a player list entry, a moment after the body', sk.add && sk.add.at >= p._at + 50 && (sk.add.raw.includes(Buffer.from('flint-java-')) || sk.add.raw.includes(Buffer.from('flint-default-skin'))), short(sk.add && [sk.add.at, p._at, sk.add.raw.length]))
  check('and the entry is taken off the list again at once', sk.remove && sk.remove.at - sk.add.at < 50, short(sk.remove && [sk.remove.at, sk.add.at]))

  // ---- Named, posed. ----
  p = await summon(ax + 2, fy, az, '{CustomName:"Bob",CustomNameVisible:1b,pose:"crouching",Tags:["b"]}')
  const b = p && BigInt(p.runtime_id)
  check('its custom name is its name tag, always shown', p && meta(p, 'nametag') === 'Bob' && meta(p, 'always_show_nametag') === 1, short(p && [meta(p, 'nametag'), meta(p, 'always_show_nametag')]))
  check('crouching sneaks, 1.5 tall', p && meta(p, 'flags') && meta(p, 'flags').sneaking && near(meta(p, 'boundingbox_height'), 1.5), short(p && [meta(p, 'flags'), meta(p, 'boundingbox_height')]))
  await rcon.cmd('data merge entity @e[tag=b,limit=1] {pose:"swimming"}')
  await sleep(500)
  const fl = lastData(b, 'flags')
  check('swimming after /data merge: the swimming flag, 0.6 tall', fl && fl.swimming && !fl.sneaking && near(lastData(b, 'boundingbox_height'), 0.6), short([fl, lastData(b, 'boundingbox_height')]))
  await rcon.cmd('data merge entity @e[tag=b,limit=1] {pose:"fall_flying"}')
  await sleep(500)
  check('gliding glides', lastData(b, 'flags') && lastData(b, 'flags').gliding, short(lastData(b, 'flags')))

  // ---- Another profile, another skin entry. ----
  nl = got.list.length
  const nb = count('add_player')
  await rcon.cmd('data merge entity @e[tag=a,limit=1] {profile:{name:"Al",id:[I;0,0,0,1]}}')
  await sleep(600)
  sk = skinOf(a, nl)
  check('a new profile sends the skin again, on the same body', sk.add && sk.remove && count('add_player') === nb, short([sk.add && sk.add.at, sk.remove && sk.remove.at, count('add_player') - nb]))
  nl = got.list.length
  await rcon.cmd('data merge entity @e[tag=a,limit=1] {pose:"crouching"}')
  await sleep(600)
  check('other changes do not', !skinOf(a, nl).add, short(got.list.slice(nl)))

  // ---- The line under its name, lying down, the other hand. ----
  p = await summon(ax, fy, az + 5, '{CustomName:{text:"Guard",color:"red"},CustomNameVisible:1b,description:{text:"Keeper of keys",color:"gold"},main_hand:"left",equipment:{mainhand:{id:"stone",count:1}},Tags:["d"]}')
  const dd = p && BigInt(p.runtime_id)
  check('its description stands under its name, both in their colours', p && meta(p, 'nametag') === '\u00a7r\u00a7cGuard\u00a7r' && meta(p, 'score_tag') === '\u00a7r\u00a76Keeper of keys\u00a7r', short(p && [meta(p, 'nametag'), meta(p, 'score_tag')]))
  const hands = from => since('mob_equipment', from).filter(q => BigInt(q.runtime_entity_id) === dd).map(q => [q.window_id, q.item.network_id > 0].join())
  check('a left-handed one holds its things in the left hand', p && !(p.held_item && p.held_item.network_id > 0) && hands(0).includes('offhand,true') && hands(0).includes('inventory,false'), short([p && p.held_item, hands(0)]))
  let nq = count('mob_equipment')
  await rcon.cmd('data merge entity @e[tag=d,limit=1] {main_hand:"right",hide_description:1b}')
  await sleep(500)
  check('and in the right one when it changes hands', hands(nq).includes('inventory,true') && hands(nq).includes('offhand,false'), short(hands(nq)))
  check('a hidden description is gone', lastData(dd, 'score_tag') === '', short(lastData(dd, 'score_tag')))
  await rcon.cmd('data merge entity @e[tag=d,limit=1] {pose:"sleeping"}')
  await sleep(500)
  const bed = lastData(dd, 'player_bed_position')
  check('posed asleep it lies down where it is', lastData(dd, 'player_flags') === 2 && bed && bed.x === Math.floor(ax) && bed.y === fy && bed.z === Math.floor(az + 5), short([lastData(dd, 'player_flags'), bed]))
  const na = count('animate')
  await rcon.cmd('data merge entity @e[tag=d,limit=1] {pose:"standing"}')
  await sleep(500)
  check('and gets up again', lastData(dd, 'player_flags') === 0 && since('animate', na).some(q => BigInt(q.runtime_entity_id) === dd), short([lastData(dd, 'player_flags'), since('animate', na)]))
  p = await summon(ax + 2, fy, az + 5, '{pose:"sleeping",Tags:["e"]}')
  check('one that comes lying is told so at once', p && meta(p, 'player_flags') === 2 && meta(p, 'player_bed_position'), short(p && [meta(p, 'player_flags'), meta(p, 'player_bed_position')]))

  // ---- The game's own skins, and hidden layers (needs Mojang's server or FLINT_CLIENT_JAR). ----
  const pixels = raw => {
    const i = raw.indexOf(Buffer.from([64, 0, 0, 0, 64, 0, 0, 0, 0x80, 0x80, 1]))
    return i < 0 ? null : raw.slice(i + 11, i + 11 + 16384)
  }
  const seen = (px, x0, y0, w, h) => { let n = 0; for (let y = y0; y < y0 + h; y++) for (let x = x0; x < x0 + w; x++) if (px[(y * 64 + x) * 4 + 3]) n++; return n }
  nl = got.list.length
  p = await summon(ax + 4, fy, az + 5, '{profile:{texture:"entity/player/wide/kai",model:"wide"},Tags:["s"]}', 3000)
  const st1 = p && BigInt(p.runtime_id)
  let px = skinOf(st1, nl).add && pixels(skinOf(st1, nl).add.raw)
  const wide = raw => raw.includes(Buffer.from('geometry.humanoid.custom"')) || !raw.includes(Buffer.from('customSlim"}}'))
  check('one of the game\'s own skins, by its name', px && seen(px, 8, 8, 8, 8) === 64 && seen(px, 16, 32, 24, 16) === 296 && wide(skinOf(st1, nl).add.raw), short(px && [seen(px, 8, 8, 8, 8), seen(px, 16, 32, 24, 16)]))
  nl = got.list.length
  await rcon.cmd('data merge entity @e[tag=s,limit=1] {hidden_layers:["hat","jacket"]}')
  await sleep(800)
  const bare = skinOf(st1, nl).add && pixels(skinOf(st1, nl).add.raw)
  check('without its jacket when that is hidden', bare && seen(bare, 16, 32, 24, 16) === 0 && seen(bare, 8, 8, 8, 8) === 64, short(bare && [seen(bare, 16, 32, 24, 16), seen(bare, 8, 8, 8, 8)]))

  // ---- A name to look up (the server may not reach Mojang: then the default skin). ----
  nl = got.list.length
  p = await summon(ax + 4, fy, az, '{profile:"Notch",Tags:["n"]}', 4000)
  const n = p && BigInt(p.runtime_id)
  sk = skinOf(n, nl)
  check('a mannequin named after a player still gets a skin', p && sk.add && sk.remove, short([p && p.runtime_id, sk.add && sk.add.raw.length]))

  // ---- Falling, dressed, hurt and killed. ----
  p = await summon(ax, fy + 5, az + 3, '{Tags:["f"],equipment:{mainhand:{id:"stone",count:1},head:{id:"iron_helmet",count:1}}}', 2500)
  const f = p && BigInt(p.runtime_id)
  check('it holds what it holds', p && p.held_item && p.held_item.network_id > 0, short(p && p.held_item))
  const armour = (got.mob_armor_equipment || []).find(q => BigInt(q.runtime_entity_id) === f)
  check('and wears what it wears', armour && armour.helmet && armour.helmet.network_id > 0, short(armour && armour.helmet))
  const fm = (got.move_entity || []).filter(q => BigInt(q.runtime_entity_id) === f)
  const last = fm[fm.length - 1]
  check('a falling one lands, moved with a player\'s origin (its eyes)', last && near(last.position.y, fy + 1.62, 0.01) && near(last.position.x, ax), short(last && last.position))
  let nev = count('entity_event')
  await rcon.cmd('damage @e[tag=f,limit=1] 2')
  await sleep(500)
  const evs = () => since('entity_event', nev).filter(q => BigInt(q.runtime_entity_id) === f).map(q => q.event_id)
  check('a hit hurts it', evs().includes('hurt_animation') || evs().includes(2), short(evs()))
  nev = count('entity_event')
  await rcon.cmd('kill @e[tag=f]')
  await sleep(2000)
  check('killed, it dies', evs().includes('death_animation') || evs().includes(3), short(evs()))
  check('and goes away', (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === f), short(since('remove_entity', 0).slice(-3)))

  // ---- Never left on the player list. ----
  const figures = new Map()
  for (const e of got.list) if (e.add && e.id !== BigInt(sg.runtime_entity_id)) figures.set(e.uuid, true); else if (!e.add) figures.set(e.uuid, false)
  check('no mannequin is left on the player list', [...figures.values()].every(v => !v), short([...figures.entries()]))
  await rcon.cmd('kill @e[type=mannequin]')
  rcon.close()
  finish()
})
setTimeout(() => { results.push(['finished in time', false, '']); finish() }, 90000)
